use super::*;

/// Player relation map (matching C++ PlayerRelationMap)
pub(crate) type PlayerRelationMapType = HashMap<PlayerIndex, Relationship>;

#[derive(Debug, Clone)]
pub(crate) struct PlayerRelationMap {
    pub(crate) map: PlayerRelationMapType,
}

impl PlayerRelationMap {
    pub(crate) fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }
}

impl Default for PlayerRelationMap {
    fn default() -> Self {
        Self::new()
    }
}

/// Special power ready timer (matching C++ SpecialPowerReadyTimerType)
#[derive(Debug, Clone)]
pub(crate) struct SpecialPowerReadyTimer {
    pub(super) template_id: UnsignedInt,
    pub(super) ready_frame: UnsignedInt,
}

impl SpecialPowerReadyTimer {
    pub(crate) fn new() -> Self {
        Self {
            template_id: INVALID_ID,
            ready_frame: 0xffffffff,
        }
    }
}

impl Default for SpecialPowerReadyTimer {
    fn default() -> Self {
        Self::new()
    }
}

/// Player template interface
#[derive(Debug, Clone)]
pub struct PlayerTemplate {
    /// C++ `m_nameKey` — copied from Common `PlayerTemplate::name_key`.
    pub(crate) name_key: NameKeyType,
    pub(crate) name: String,
    pub side: String,
    pub base_side: String,
    pub display_name: String,
    /// C++ `m_playableSide`. Default `false` matches `PlayerTemplate::PlayerTemplate()`.
    pub(crate) playable: bool,
    pub(crate) is_observer: bool,
    pub(crate) old_faction: bool,
    pub(crate) starting_money: Money,
    pub(crate) preferred_color: u32,
    pub(crate) starting_building: String,
    pub(crate) starting_units: Vec<String>,
    pub(crate) score_screen_image: String,
    pub(crate) score_screen_music: String,
    pub(crate) load_screen_image: String,
    pub(crate) load_screen_music: String,
    pub(crate) head_water_mark: String,
    pub(crate) flag_water_mark: String,
    pub(crate) enabled_image: String,
    pub(crate) side_icon_image: String,
    pub(crate) general_image: String,
    pub(crate) beacon_name: String,
    pub(crate) army_tooltip: String,
    pub(crate) features: String,
    pub(crate) medallion_regular: String,
    pub(crate) medallion_hilite: String,
    pub(crate) medallion_select: String,
    pub(crate) purchase_science_command_set_rank1: String,
    pub(crate) purchase_science_command_set_rank3: String,
    pub(crate) purchase_science_command_set_rank8: String,
    pub(crate) special_power_shortcut_command_set: String,
    pub(crate) special_power_shortcut_win_name: String,
    pub(crate) special_power_shortcut_button_count: Int,
    pub(crate) player_allies: String,
    pub(crate) player_enemies: String,
    pub(super) intrinsic_sciences: ScienceVec,
    pub(super) intrinsic_science_purchase_points: Int,
    pub(super) production_cost_changes: HashMap<String, Real>,
    pub(super) production_time_changes: HashMap<String, Real>,
    pub(super) production_veterancy_levels: HashMap<String, VeterancyLevel>,
}

impl PlayerTemplate {
    pub fn new(name: String) -> Self {
        // C++ constructs with `NAMEKEY_INVALID` then `setNameKey` after `initFromINI`.
        // Bind the namekey here so `new(name)` matches Common's post-parse end-state.
        let name_key = if name.is_empty() {
            NAMEKEY_INVALID
        } else {
            NameKeyGenerator::name_to_key(&name)
        };
        Self {
            name_key,
            name,
            side: String::new(),
            base_side: String::new(),
            display_name: String::new(),
            playable: false,
            is_observer: false,
            old_faction: false,
            starting_money: Money::new(),
            preferred_color: 0,
            starting_building: String::new(),
            starting_units: vec![String::new(); MAX_MP_STARTING_UNITS],
            score_screen_image: String::new(),
            score_screen_music: String::new(),
            load_screen_image: String::new(),
            load_screen_music: String::new(),
            head_water_mark: String::new(),
            flag_water_mark: String::new(),
            enabled_image: String::new(),
            side_icon_image: String::new(),
            general_image: String::new(),
            beacon_name: String::new(),
            army_tooltip: String::new(),
            features: String::new(),
            medallion_regular: String::new(),
            medallion_hilite: String::new(),
            medallion_select: String::new(),
            purchase_science_command_set_rank1: String::new(),
            purchase_science_command_set_rank3: String::new(),
            purchase_science_command_set_rank8: String::new(),
            special_power_shortcut_command_set: String::new(),
            special_power_shortcut_win_name: String::new(),
            special_power_shortcut_button_count: 0,
            player_allies: String::new(),
            player_enemies: String::new(),
            intrinsic_sciences: Vec::new(),
            intrinsic_science_purchase_points: 0,
            production_cost_changes: HashMap::new(),
            production_time_changes: HashMap::new(),
            production_veterancy_levels: HashMap::new(),
        }
    }

    pub fn from_common(
        template: &game_engine::common::rts::player_template::PlayerTemplate,
    ) -> Self {
        let mut result = Self::new(template.name.clone());
        result.apply_common(template);
        result
    }

    pub(crate) fn apply_common(
        &mut self,
        template: &game_engine::common::rts::player_template::PlayerTemplate,
    ) {
        self.name_key = template.name_key;
        self.name = template.name.clone();
        self.side = template.side.clone();
        self.base_side = template.base_side.clone();
        self.display_name = template.display_name.clone();
        self.playable = template.playable;
        self.is_observer = template.is_observer;
        self.old_faction = template.old_faction;
        self.starting_money = template.starting_money.clone();
        self.preferred_color = template.preferred_color;
        self.starting_building = template.starting_building.clone();
        // C++ `m_startingUnits[MAX_MP_STARTING_UNITS]` is a fixed array.
        self.starting_units = template.starting_units.clone();
        self.starting_units
            .resize(MAX_MP_STARTING_UNITS, String::new());
        self.score_screen_image = template.score_screen_image.clone();
        self.score_screen_music = template.score_screen_music.clone();
        self.load_screen_image = template.load_screen_image.clone();
        self.load_screen_music = template.load_screen_music.clone();
        self.head_water_mark = template.head_water_mark.clone();
        self.flag_water_mark = template.flag_water_mark.clone();
        self.enabled_image = template.enabled_image.clone();
        self.side_icon_image = template.side_icon_image.clone();
        self.general_image = template.general_image.clone();
        self.beacon_name = template.beacon_name.clone();
        self.army_tooltip = template.army_tooltip.clone();
        self.features = template.features.clone();
        self.medallion_regular = template.medallion_regular.clone();
        self.medallion_hilite = template.medallion_hilite.clone();
        self.medallion_select = template.medallion_select.clone();
        self.purchase_science_command_set_rank1 =
            template.purchase_science_command_set_rank1.clone();
        self.purchase_science_command_set_rank3 =
            template.purchase_science_command_set_rank3.clone();
        self.purchase_science_command_set_rank8 =
            template.purchase_science_command_set_rank8.clone();
        self.special_power_shortcut_command_set =
            template.special_power_shortcut_command_set.clone();
        self.special_power_shortcut_win_name = template.special_power_shortcut_win_name.clone();
        self.special_power_shortcut_button_count = template.special_power_shortcut_button_count;
        self.player_allies = template.player_allies.clone();
        self.player_enemies = template.player_enemies.clone();
        self.intrinsic_science_purchase_points = template.intrinsic_science_purchase_points;

        self.production_cost_changes = template.production_cost_changes.clone();
        self.production_time_changes = template.production_time_changes.clone();
        self.production_veterancy_levels = template
            .production_veterancy_levels
            .iter()
            .map(|(name, level)| {
                let mapped = match level {
                    game_engine::common::game_common::VeterancyLevel::Regular => {
                        crate::common::VeterancyLevel::Regular
                    }
                    game_engine::common::game_common::VeterancyLevel::Veteran => {
                        crate::common::VeterancyLevel::Veteran
                    }
                    game_engine::common::game_common::VeterancyLevel::Elite => {
                        crate::common::VeterancyLevel::Elite
                    }
                    game_engine::common::game_common::VeterancyLevel::Heroic => {
                        crate::common::VeterancyLevel::Heroic
                    }
                };
                (name.clone(), mapped)
            })
            .collect();

        // C++ `parseScienceVector` → `friend_lookupScience` stores NAMEKEY as
        // ScienceType. Resolve via the store when present; otherwise use the
        // same namekey so from_common still copies INI sciences.
        self.intrinsic_sciences.clear();
        for name in template.get_intrinsic_sciences() {
            if name.is_empty() || name.eq_ignore_ascii_case("None") {
                continue;
            }
            let looked_up = get_science_store()
                .map(|store| store.get_science_from_internal_name(name))
                .unwrap_or(SCIENCE_INVALID);
            let science = if looked_up != SCIENCE_INVALID {
                looked_up
            } else {
                NameKeyGenerator::name_to_key(name) as ScienceType
            };
            self.intrinsic_sciences.push(science);
        }
    }

    pub(crate) fn hydrate_from_common_store(&mut self) {
        ensure_player_templates_loaded();
        let store = get_player_template_store();
        if let Some(found) = store.find_template(&self.name) {
            self.apply_common(found);
        } else if !self.name.is_empty() {
            log::warn!(
                "PlayerTemplate '{}' not found in store (map may be obsolete)",
                self.name
            );
        }
    }

    /// C++ `getIntrinsicSciences()`
    pub(crate) fn get_intrinsic_sciences(&self) -> &ScienceVec {
        &self.intrinsic_sciences
    }

    /// C++ `getIntrinsicSciencePurchasePoints()`
    pub(crate) fn get_intrinsic_science_purchase_points(&self) -> Int {
        self.intrinsic_science_purchase_points
    }
}

#[derive(Debug, Clone)]
pub(super) struct KindOfPercentProductionChange {
    pub(super) kind_of: KindOfMaskType,
    pub(super) percent: Real,
    pub(super) refs: u32,
}
