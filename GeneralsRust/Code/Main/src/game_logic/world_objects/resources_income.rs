//! Host objects `impl GameLogic` — `resources_income`.
//! player resources, deposits, hacker, supply drop. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[derive(Default)]
struct RestoredPowerFold {
    tick: (i32, i32),
    legacy: (i32, i32),
    legacy_bonus: i32,
}

impl GameLogic {
    /// Object::getControllingPlayer reads its actual Team's controller. A
    /// missing owner stays missing; faction labels never create ownership.
    /// Existing inactive Players remain controllers until an actual Team change.
    pub(crate) fn player_owner_for_host_object(&self, object: &Object) -> Option<u32> {
        object
            .owner_player_id
            .filter(|id| self.players.contains_key(id))
    }

    /// A deferred event retains its exact controller identity. NULL and a
    /// retired controller cannot resolve to another same-faction Player.
    pub(in super::super) fn player_owner_for_event(
        &self,
        owner_player_id: Option<u32>,
        _team: Team,
    ) -> Option<u32> {
        owner_player_id.filter(|id| self.players.contains_key(id))
    }

    /// BuildAssistant retains UNDER_CONSTRUCTION on instant structures.
    /// Only the explicit Player completion operation admits their power; full
    /// factory HP/percent during ordinary onCreate does not establish completion.
    pub(super) fn object_contributes_power(object: &Object) -> bool {
        // Object::~Object removes the Team contribution, after onDie/onDelete.
        // The resource phase can run in between while the actor is still installed.
        object.is_constructed() || object.construction_power_admitted
    }

    /// Player.cpp:1653 calls Object::friend_adjustPowerForPlayer even when
    /// BuildAssistant leaves UNDER_CONSTRUCTION set after instant building.
    pub(crate) fn admit_completed_structure_power(&mut self, id: ObjectId) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let Some(owner) = object.owner_player_id else {
            return;
        };
        if let Some(energy) = Self::template_energy_for_player(object) {
            self.signal_template_energy_delta(owner, energy, true);
        } else if object.get_template().energy_production.is_none()
            && (object.power_provided != 0 || object.power_consumed != 0)
        {
            // Older templates can still have power from BuildingData defaults.
            // Preserve their derived totals until those defaults are migrated.
            let totals = self.power_totals_for_player(owner);
            if let Some(player) = self.players.get_mut(&owner) {
                Self::apply_derived_power(player, totals, self.frame);
            }
        }
    }

    pub(super) fn omit_disabled_production_from_grid(object: &Object) -> bool {
        object.has_disabled_type()
            && object
                .get_template()
                .energy_production
                .unwrap_or(object.power_provided)
                > 0
    }

    fn accumulate_object_power(produced: &mut i32, consumed: &mut i32, object: &Object) {
        // Object::friend_adjustPowerForPlayer excludes disabled producers.
        // Persisted production already includes any Overcharge bonus.
        if !Self::omit_disabled_production_from_grid(object) {
            *produced = produced.saturating_add(object.power_provided);
        }
        *consumed = consumed.saturating_add(object.power_consumed.abs());
    }

    fn power_totals_for_player(&self, player_id: u32) -> (i32, i32) {
        let (mut produced, mut consumed) = (0, 0);
        for object in self.objects.registered_values() {
            if object.owner_player_id == Some(player_id) && Self::object_contributes_power(object) {
                Self::accumulate_object_power(&mut produced, &mut consumed, object);
            }
        }
        (produced, consumed)
    }

    fn rebuild_player_power(&mut self) {
        // This pass has no callbacks. Accumulate directly into the receiving
        // Players and finish their projections before publishing any results.
        for player in self.players.values_mut() {
            player.power_produced = 0;
            player.power_consumed = 0;
        }
        // Read each Object once and keep the saturating fold in registration
        // order for each individual controller, including same-faction Players.
        for object in self.objects.registered_values() {
            if object.power_provided == 0 && object.power_consumed == 0 {
                continue;
            }
            if Self::object_contributes_power(object)
                && let Some(player) = object
                    .owner_player_id
                    .and_then(|id| self.players.get_mut(&id))
            {
                Self::accumulate_object_power(
                    &mut player.power_produced,
                    &mut player.power_consumed,
                    object,
                );
            }
        }
        for player in self.players.values_mut() {
            Self::apply_derived_power(
                player,
                (player.power_produced, player.power_consumed),
                self.frame,
            );
        }
    }

    fn apply_derived_power(player: &mut Player, (produced, consumed): (i32, i32), frame: u32) {
        player.power_produced = produced.wrapping_add(player.power_production_adjustment);
        player.power_consumed = consumed.wrapping_add(player.power_consumption_adjustment);
        // Preserve canonical production while exposing only the sabotage mask.
        // C++ getProduction/hasSufficientPower recover at frame == deadline.
        player.refresh_energy_projection_at(frame);
    }

    /// C++ Energy::xfer omits derived totals because object loading restores
    /// them before observers run. All object/status tails must finish first.
    /// This boundary does not age sabotage, publish economy events, or tick.
    pub(crate) fn restore_player_power(&mut self) {
        for player in self.players.values_mut() {
            player.power_production_adjustment = 0;
            player.power_consumption_adjustment = 0;
        }
        // PowerPlantUpgrade and OverchargeBehavior loadPostProcess credit
        // the current controller even when its producer is disabled.
        for object in self
            .objects
            .registered_values()
            .filter(|object| Self::omit_disabled_production_from_grid(object))
        {
            if let Some(player) = object
                .owner_player_id
                .and_then(|id| self.players.get_mut(&id))
            {
                player.power_production_adjustment = player
                    .power_production_adjustment
                    .wrapping_add(object.active_plant_power_bonus_output());
            }
        }
        self.rebuild_player_power();
    }

    pub(super) fn reconcile_loaded_power_with_tick_fold(
        &mut self,
        saved_team: impl Fn(ObjectId) -> Option<u32>,
    ) {
        let mut totals: game_engine::common::fast_hash::FxHashMap<_, RestoredPowerFold> =
            self.players.keys().map(|&id| (id, Default::default())).collect();
        for object in self.objects.registered_values() {
            let Some(totals) = object.owner_player_id.and_then(|id| totals.get_mut(&id)) else {
                continue;
            };
            let constructed = Self::object_contributes_power(object);
            if constructed {
                let (produced, consumed) = &mut totals.tick;
                Self::accumulate_object_power(produced, consumed, object);
            }
            if saved_team(object.id).is_some() && object.get_template().energy_production.is_some() {
                continue;
            }
            if constructed {
                let (produced, consumed) = &mut totals.legacy;
                Self::accumulate_object_power(produced, consumed, object);
            }
            if Self::omit_disabled_production_from_grid(object) {
                totals.legacy_bonus = totals
                    .legacy_bonus
                    .wrapping_add(object.active_plant_power_bonus_output());
            }
        }
        for (id, player) in &mut self.players {
            let totals = &totals[id];
            // Transfer the replay's result into the transitional tick fold.
            // Physical disable edges may still change the grid after load.
            player.power_produced = player
                .power_produced
                .wrapping_add(totals.legacy.0)
                .wrapping_add(totals.legacy_bonus);
            player.power_consumed = player.power_consumed.wrapping_add(totals.legacy.1);
            player.power_production_adjustment = player.power_produced.wrapping_sub(totals.tick.0);
            player.power_consumption_adjustment = player.power_consumed.wrapping_sub(totals.tick.1);
            player.refresh_energy_projection_at(self.frame);
        }
    }

    pub(super) fn record_power_projection(&mut self, player_id: u32) {
        if let Some(player) = self.players.get(&player_id) {
            self.economy_events.record(
                player_id,
                player.resources.supplies,
                player.power_available,
            );
        }
    }

    pub(in super::super) fn update_player_resources(&mut self, _dt: f32) {
        self.rebuild_player_power();
        for player in self.players.values() {
            self.economy_events.record(
                player.id,
                player.resources.supplies,
                player.power_available,
            );
        }
    }

    /// GLA Black Market residual cash (AutoDepositUpdate residual).
    ///
    /// Retail FactionBuilding.ini GLABlackMarket:
    /// DepositAmount=20, DepositTiming=2000 ms → 60 logic frames @ 30 FPS.
    /// Floating cash text residual: GUI:AddCash @ pos+Z10, player color | A230.
    /// Fail-closed: not full InGameUI GPU draw / InitialCaptureBonus (retail 0).
    pub(crate) fn apply_auto_deposit_event(
        &mut self,
        ev: crate::game_logic::host_auto_deposit_log::AutoDepositEvent,
    ) {
        use crate::game_logic::host_auto_deposit_log::AutoDepositKind;
        use crate::game_logic::host_oil_derrick::{
            HostAutoDepositFloatingText, should_display_stealthed_floating_cash,
        };

        if ev.amount == 0 {
            return;
        }
        let frame = self.frame;
        let owner_player_id = self.player_owner_for_event(ev.owner_player_id, ev.team);
        let deposited = match ev.kind {
            AutoDepositKind::BlackMarket => {
                // GW already advanced next_deposit_frame; keep registry schedule in lockstep.
                self.black_markets
                    .set_next_deposit(ev.id, ev.next_deposit_frame);
                self.black_markets.force_record_deposit(ev.id, ev.amount)
            }
            AutoDepositKind::OilDerrick => {
                let boost = ev.supply_lines_boost;
                self.oil_derricks
                    .set_next_deposit(ev.id, ev.next_deposit_frame);
                let d = self.oil_derricks.force_record_deposit(ev.id, ev.amount, boost);
                if boost > 0 {
                    self.oil_derricks.supply_lines_boost_cash_total = self
                        .oil_derricks
                        .supply_lines_boost_cash_total
                        .saturating_add(boost);
                }
                d
            }
        };
        if deposited == 0 {
            return;
        }
        if let Some(pid) = owner_player_id {
            if let Some((player, economy_events)) = self.player_and_economy_events_mut(pid) {
                player.credit_supplies(deposited, economy_events);
                // C++ AutoDepositUpdate.cpp:148 addMoneyEarned(m_depositAmount)
                // — SupplyLines boost is deposited but not scored.
                let earned = match ev.kind {
                    AutoDepositKind::BlackMarket => deposited,
                    AutoDepositKind::OilDerrick => {
                        deposited.saturating_sub(ev.supply_lines_boost.min(deposited))
                    }
                };
                player.add_money_earned(earned);
            }
        }
        let player_color = owner_player_id
            .and_then(|player_id| self.players.get(&player_id))
            .map(|player| player.color_rgb)
            .unwrap_or((200, 200, 200));
        let is_local = owner_player_id
            .map(|player_id| self.is_local_player(player_id))
            .unwrap_or(false);
        // InGameUI.cpp:4955 checks the script-controlled icon flag when
        // adding text. Hidden income still credits the owner on this frame.
        let show = self.get_draw_icon_ui()
            && should_display_stealthed_floating_cash(ev.stealthed, ev.detected, is_local);
        let mut float_pos = ev.pos;
        float_pos.y += 10.0;
        match ev.kind {
            AutoDepositKind::BlackMarket => {
                if show {
                    self.black_markets
                        .record_floating_text(HostAutoDepositFloatingText::new(
                            ev.id,
                            float_pos,
                            deposited,
                            player_color,
                            frame,
                            false,
                        ));
                } else {
                    self.black_markets.record_floating_text_suppressed();
                }
            }
            AutoDepositKind::OilDerrick => {
                if show {
                    self.oil_derricks
                        .record_floating_text(HostAutoDepositFloatingText::new(
                            ev.id,
                            float_pos,
                            deposited,
                            player_color,
                            frame,
                            false,
                        ));
                } else {
                    self.oil_derricks.record_floating_text_suppressed();
                }
            }
        }
        // Money::deposit audio is queued by credit_supplies (MoneyDepositSound).
    }

    pub(in super::super) fn update_black_market_deposits(&mut self) {
        use crate::game_logic::host_black_market::{
            is_black_market_template, is_fake_black_market_template,
            is_legal_black_market_income_source, legacy_black_market_auto_deposit_values,
        };

        use crate::game_logic::host_oil_derrick::{
            AutoDepositValues, HostAutoDepositFloatingText, auto_deposit_upgraded_supply_boost,
            auto_deposit_values,
        };

        let frame = self.frame;
        let markets: Vec<(
            ObjectId,
            Team,
            Option<u32>,
            Vec3,
            bool,
            bool,
            bool,
            AutoDepositValues,
        )> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                let traits = obj.get_template().legacy_traits_for_name(&obj.template_name);
                let fake = traits.map_or_else(
                    || is_fake_black_market_template(&obj.template_name),
                    |traits| traits.fake_black_market,
                );
                let is_bm = fake
                    || obj.is_kind_of(KindOf::FSBlackMarket)
                    || traits.map_or_else(
                        || is_black_market_template(&obj.template_name),
                        |traits| traits.black_market,
                    );
                if !is_bm {
                    return None;
                }
                // Track constructed non-neutral markets even while disabled so
                // C++ GameLogic sleepy-skip freezes m_depositOnFrame (no forget).
                let is_neutral = obj.team == Team::Neutral;
                if !is_legal_black_market_income_source(
                    obj.is_alive(),
                    obj.is_constructed() && !obj.status.under_construction,
                    is_neutral,
                    false,
                ) {
                    return None;
                }
                let values = auto_deposit_values(
                    obj.get_template(),
                    legacy_black_market_auto_deposit_values(!fake),
                );
                Some((
                    *id,
                    obj.team,
                    obj.owner_player_id,
                    obj.get_position(),
                    obj.status.stealthed,
                    obj.status.detected,
                    obj.is_disabled(),
                    values,
                ))
            })
            .collect();

        // Forget destroyed markets so re-builds reschedule cleanly.
        let live: std::collections::HashSet<ObjectId> = markets
            .iter()
            .map(|(id, _, _, _, _, _, _, _)| *id)
            .collect();
        let stale: Vec<ObjectId> = self
            .black_markets
            .next_deposit_keys()
            .into_iter()
            .filter(|id| !live.contains(id))
            .collect();
        for id in stale {
            self.black_markets.forget(id);
        }

        for (market_id, team, object_owner, pos, stealthed, detected, disabled, values) in markets {
            let owner_player_id = self.player_owner_for_event(object_owner, team);
            let boost = self.objects.get(&market_id).map_or(0, |obj| {
                auto_deposit_upgraded_supply_boost(obj.get_template(), None, |upgrade| {
                    owner_player_id
                        .and_then(|player_id| self.players.get(&player_id))
                        .is_some_and(|player| player.has_unlocked_upgrade(upgrade))
                })
            });
            let interval = values.deposit_interval_frames;
            // C++ GameLogic.cpp:3715-3718: AutoDepositUpdate is not called while
            // disabled; m_depositOnFrame stays put (freeze, not miss-and-reschedule).
            let next_deposit = self.black_markets.ensure_scheduled(market_id, frame, interval);
            if disabled || frame < next_deposit {
                continue;
            }

            // AutoDepositUpdate::update re-arms m_depositOnFrame before the
            // amount/construction gates. Even a zero or non-money deposit therefore
            // consumes this frame's schedule slot.
            let money_amount = if values.deposit_amount > 0 {
                values.deposit_amount.wrapping_add(boost)
            } else {
                0
            };
            let deposit_amount = if values.actual_money && values.deposit_amount > 0 {
                money_amount as u32
            } else {
                0
            };
            let deposited = self
                .black_markets
                .try_deposit(market_id, frame, interval, deposit_amount);

            // C++ AutoDepositUpdate.cpp:143-149 — only `m_isActualMoney`
            // credits `Money::deposit`; the score is always the authored base
            // DepositAmount, not the upgrade-boosted moneyAmount.
            if deposited != 0 {
                if let Some(player_id) = owner_player_id {
                    if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.credit_supplies(deposited, economy_events);
                        player.add_money_earned(values.deposit_amount as u32);
                    }
                }
            }
            if money_amount <= 0 {
                continue;
            }
            let display_amount = money_amount as u32;
            let player_color = owner_player_id
                .and_then(|player_id| self.players.get(&player_id))
                .map(|player| player.color_rgb)
                .unwrap_or((200, 200, 200));
            let is_local = owner_player_id
                .map(|player_id| self.is_local_player(player_id))
                .unwrap_or(false);
            // AutoDeposit floating text residual + STEALTHED local display gate.
            // Structure geometry scatter residual (±0.3 major/minor radius).
            use crate::game_logic::host_oil_derrick::{
                OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS, should_display_stealthed_floating_cash,
                structure_floating_text_scatter,
            };
            if self.get_draw_icon_ui() && should_display_stealthed_floating_cash(stealthed, detected, is_local) {
                let radius = self
                    .objects
                    .get(&market_id)
                    .map(|o| o.selection_radius.max(OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS))
                    .unwrap_or(OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS);
                let (dx, dz) = structure_floating_text_scatter(
                    market_id.0.wrapping_add(frame),
                    radius,
                    radius,
                );
                let float_pos = Vec3::new(pos.x + dx, pos.y, pos.z + dz);
                self.black_markets.record_geometry_scatter();
                self.black_markets
                    .record_floating_text(HostAutoDepositFloatingText::new(
                        market_id,
                        float_pos,
                        display_amount,
                        player_color,
                        frame,
                        false,
                    ));
            } else {
                self.black_markets.record_floating_text_suppressed();
            }
        }
    }

    /// Tech Oil Derrick residual cash (AutoDepositUpdate residual).
    ///
    /// Retail CivilianBuilding.ini TechOilDerrick:
    /// DepositAmount=200, DepositTiming=12000 ms → 360 logic frames @ 30 FPS,
    /// InitialCaptureBonus=1000 once when first non-neutral owned,
    /// UpgradedBoost SupplyLines +20, floating cash text residual.
    /// Fail-closed: not full InGameUI GPU draw (STEALTHED local display gate residual closed).
    pub(in super::super) fn update_oil_derrick_deposits(&mut self) {
        use crate::game_logic::host_oil_derrick::is_oil_derrick_template;
        let derrick_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                obj.get_template()
                    .legacy_traits_for_name(&obj.template_name)
                    .map_or_else(
                        || is_oil_derrick_template(&obj.template_name),
                        |traits| traits.oil_derrick,
                    )
                    .then_some(id)
            })
            .collect();
        self.update_oil_derrick_deposits_for(&derrick_ids);
    }

    pub(in super::super) fn update_oil_derrick_deposits_for(&mut self, derrick_ids: &[ObjectId]) {
        use crate::game_logic::host_oil_derrick::{
            AutoDepositValues, HostAutoDepositFloatingText, LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
            OIL_DERRICK_SUPPLY_LINES_BOOST, OIL_DERRICK_SUPPLY_LINES_UPGRADE,
            auto_deposit_upgraded_supply_boost, auto_deposit_values,
            is_legal_oil_derrick_income_source,
        };

        let frame = self.frame;
        // Clean up any stale derrick entries that are no longer live.
        let tracked = self.oil_derricks.next_deposit_keys();
        if !tracked.is_empty() {
            for id in tracked {
                if !derrick_ids.contains(&id) {
                    self.oil_derricks.forget(id);
                }
            }
        }
        if derrick_ids.is_empty() {
            return;
        }
        // Snapshot the small set of live oil derricks (typically 0..8 per map).
        let derricks: Vec<(
            ObjectId,
            Team,
            Option<u32>,
            Vec3,
            bool,
            bool,
            bool,
            bool,
            AutoDepositValues,
        )> = derrick_ids
            .iter()
            .filter_map(|&id| {
                let obj = self.objects.get(&id)?;
                let alive = obj.is_alive();
                let constructed = obj.is_constructed() && !obj.status.under_construction;
                Some((
                    id,
                    obj.team,
                    obj.owner_player_id,
                    obj.get_position(),
                    alive,
                    constructed,
                    obj.status.stealthed,
                    obj.status.detected,
                    auto_deposit_values(obj.get_template(), LEGACY_OIL_DERRICK_AUTO_DEPOSIT),
                ))
            })
            .collect();

        for (derrick_id, team, object_owner, pos, alive, constructed, stealthed, detected, values) in
            derricks
        {
            let is_neutral = team == Team::Neutral;
            if is_neutral {
                self.oil_derricks.mark_neutral_owner(derrick_id);
            }
            if !is_legal_oil_derrick_income_source(alive, constructed, is_neutral, false) {
                continue;
            }

            let owner_player_id = self.player_owner_for_event(object_owner, team);
            let player_color = owner_player_id
                .and_then(|player_id| self.players.get(&player_id))
                .map(|player| player.color_rgb)
                .unwrap_or((200, 200, 200));
            let is_local = owner_player_id
                .map(|player_id| self.is_local_player(player_id))
                .unwrap_or(false);
            let boost = self.objects.get(&derrick_id).map_or(0, |obj| {
                auto_deposit_upgraded_supply_boost(
                    obj.get_template(),
                    Some((
                        OIL_DERRICK_SUPPLY_LINES_UPGRADE,
                        OIL_DERRICK_SUPPLY_LINES_BOOST as i32,
                    )),
                    |upgrade| {
                        owner_player_id
                            .and_then(|player_id| self.players.get(&player_id))
                            .is_some_and(|player| player.has_unlocked_upgrade(upgrade))
                    },
                )
            });
            use crate::game_logic::host_oil_derrick::should_display_stealthed_floating_cash;
            let show_float = should_display_stealthed_floating_cash(stealthed, detected, is_local);
            let interval = values.deposit_interval_frames;

            // C++ awardInitialCaptureBonus always resets depositOnFrame on
            // becomingTeamMember(yes), even when InitialCaptureBonus is spent.
            let owner_key = owner_player_id.unwrap_or(u32::MAX);
            if self
                .oil_derricks
                .note_non_neutral_gain(derrick_id, owner_key)
            {
                self.oil_derricks
                    .reschedule_after_capture(derrick_id, frame, interval);
            }
            // InitialCaptureBonus residual: first non-neutral ownership only.
            let capture_bonus_amount = values.initial_capture_bonus.max(0) as u32;
            let bonus = self
                .oil_derricks
                .try_capture_bonus(derrick_id, capture_bonus_amount);
            if bonus > 0 {
                if let Some(player_id) = owner_player_id {
                    if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.credit_supplies(bonus, economy_events);
                        // C++ AutoDepositUpdate.cpp:103 addMoneyEarned(initialCaptureBonus).
                        player.add_money_earned(bonus);
                    }
                }
            }
            if bonus > 0 && self.get_draw_icon_ui() {
                // Capture bonus floating text is not STEALTH-gated in C++ (award path).
                // Structure geometry scatter residual still applies (KINDOF_STRUCTURE).
                use crate::game_logic::host_oil_derrick::{
                    OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS, structure_floating_text_scatter,
                };
                let radius = self
                    .objects
                    .get(&derrick_id)
                    .map(|o| o.selection_radius.max(OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS))
                    .unwrap_or(OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS);
                let (dx, dz) = structure_floating_text_scatter(
                    derrick_id.0.wrapping_add(frame).wrapping_add(1),
                    radius,
                    radius,
                );
                let float_pos = Vec3::new(pos.x + dx, pos.y, pos.z + dz);
                self.oil_derricks.record_geometry_scatter();
                self.oil_derricks
                    .record_floating_text(HostAutoDepositFloatingText::new(
                        derrick_id,
                        float_pos,
                        bonus,
                        player_color,
                        frame,
                        true,
                    ));
            }

            // C++ GameLogic.cpp:3715-3718: skip AutoDepositUpdate while disabled;
            // freeze depositOnFrame (ensure schedule, do not try_deposit).
            let disabled = self
                .objects
                .get(&derrick_id)
                .is_some_and(|obj| obj.is_disabled());
            let next_deposit = self.oil_derricks.ensure_scheduled(derrick_id, frame, interval);
            if disabled || frame < next_deposit {
                continue;
            }

            // AutoDepositUpdate re-arms its schedule before the DepositAmount
            // gate. ActualMoney controls only the credit; moneyAmount still
            // drives the floating text either way.
            let money_amount = if values.deposit_amount > 0 {
                values.deposit_amount.wrapping_add(boost)
            } else {
                0
            };
            let boost_for_registry = boost.max(0) as u32;
            let deposit_amount = if values.actual_money && values.deposit_amount > 0 {
                money_amount as u32
            } else {
                0
            };
            let deposited = self.oil_derricks.try_deposit(
                derrick_id,
                frame,
                interval,
                deposit_amount,
                boost_for_registry.min(deposit_amount),
            );
            if deposited != 0 && boost_for_registry > 0 {
                self.supply_lines_bonus_cash_total = self
                    .supply_lines_bonus_cash_total
                    .saturating_add(boost_for_registry.min(deposited));
            }
            if deposited != 0 {
                if let Some(player_id) = owner_player_id {
                    if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.credit_supplies(deposited, economy_events);
                        // C++ AutoDepositUpdate.cpp:148 addMoneyEarned(m_depositAmount)
                        // — not moneyAmount (deposit + UpgradedBoost).
                        player.add_money_earned(values.deposit_amount as u32);
                    }
                }
            }
            if money_amount <= 0 {
                continue;
            }
            let display_amount = money_amount as u32;
            if self.get_draw_icon_ui() && show_float {
                use crate::game_logic::host_oil_derrick::{
                    OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS, structure_floating_text_scatter,
                };
                let radius = self
                    .objects
                    .get(&derrick_id)
                    .map(|o| o.selection_radius.max(OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS))
                    .unwrap_or(OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS);
                let (dx, dz) = structure_floating_text_scatter(
                    derrick_id.0.wrapping_add(frame),
                    radius,
                    radius,
                );
                let float_pos = Vec3::new(pos.x + dx, pos.y, pos.z + dz);
                self.oil_derricks.record_geometry_scatter();
                self.oil_derricks
                    .record_floating_text(HostAutoDepositFloatingText::new(
                        derrick_id,
                        float_pos,
                        display_amount,
                        player_color,
                        frame,
                        false,
                    ));
            } else {
                self.oil_derricks.record_floating_text_suppressed();
            }
        }
    }

    /// C++ `ActiveBody::onSubdualChange` passenger walk (leftover
    /// `order_all_passengers_to_idle` / `order_all_passengers_to_hack_internet`).
    pub(crate) fn flush_subdual_passenger_orders_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_hacker_income::is_legal_hacker_income_source;
        let mut idle_containers: Vec<ObjectId> = Vec::new();
        let mut hack_containers: Vec<ObjectId> = Vec::new();
        for (id, obj) in self.objects.registered() {
            if obj.status.pending_subdual_passenger_idle {
                idle_containers.push(*id);
            }
            if obj.status.pending_internet_center_resume_hack {
                hack_containers.push(*id);
            }
        }
        for container_id in idle_containers {
            let occupants = match self.objects.get_mut(&container_id) {
                Some(obj) => {
                    let _ = obj.take_pending_subdual_passenger_idle();
                    obj.contained_units()
                }
                None => continue,
            };
            for occ_id in occupants {
                let should_idle = if let Some(occ) = self.objects.get_mut(&occ_id) {
                    occ.status.attacking = false;
                    occ.set_status_force_attack(false);
                    occ.target = None;
                    occ.target_location = None;
                    occ.ai_state() != AIState::Idle
                } else {
                    false
                };
                if should_idle {
                    self.set_ai_state_decision_aware_with_effects(occ_id, AIState::Idle, effects)?;
                }
                // C++ `aiIdle` leaves HACK_INTERNET (`aiDoCommand` PACKING).
                self.hacker_income.stop_hacking(occ_id);
            }
        }
        let frame = self.frame;
        for container_id in hack_containers {
            let occupants = match self.objects.get_mut(&container_id) {
                Some(obj) => {
                    let _ = obj.take_pending_internet_center_resume_hack();
                    obj.contained_units()
                }
                None => continue,
            };
            for occ_id in occupants {
                let Some((is_hacker, metadata, alive, neutral, disabled_hacked)) =
                    self.objects.get(&occ_id).map(|occ| {
                        (
                            occ.is_kind_of(KindOf::MoneyHacker),
                            occ.thing().template.hack_internet_ai_update,
                            occ.is_alive(),
                            occ.team == Team::Neutral,
                            occ.status.disabled_hacked,
                        )
                    })
                else {
                    continue;
                };
                if !is_hacker {
                    continue;
                }
                let Some(metadata) = metadata else {
                    continue;
                };
                if !is_legal_hacker_income_source(alive, neutral, disabled_hacked) {
                    continue;
                }
                if !self.hacker_income.is_hacking(occ_id) {
                    let unpack_frames =
                        crate::game_logic::host_hacker_income::vary_hacker_pack_unpack_frames(
                            metadata.unpack_time_frames,
                            metadata.pack_unpack_variation_factor,
                            &self.logic_random,
                        );
                    self.hacker_income.ensure_internet_center_hacking(
                        occ_id,
                        frame,
                        unpack_frames,
                        metadata.cash_update_delay_frames(true),
                    );
                }
            }
        }
        Ok(())
    }

    pub(crate) fn update_hacker_income_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_hacker_income::is_legal_hacker_income_source;
        self.flush_subdual_passenger_orders_with_effects(effects)?;
        self.tick_hacker_pack_phases(effects)?;

        let frame = self.frame;

        let draw_icon_ui = self.get_draw_icon_ui();
        // Snapshot internet-center membership for container queries.
        let internet_centers: std::collections::HashSet<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                let is_ic = obj.thing().template.contain_module.kind
                    == crate::game_logic::ContainModuleKind::InternetHack
                    && obj.thing().template.contain_module.admission
                        == crate::game_logic::ContainAdmission::MoneyHackerOnly
                    && obj.is_constructed()
                    && !obj.status.under_construction
                    && !obj.status.sold;
                if is_ic { Some(*id) } else { None }
            })
            .collect();

        // Collect residual hackers with container / legal gates.
        struct HackerSnap {
            id: ObjectId,
            birth: std::sync::Weak<()>,
            team: Team,
            owner_player_id: Option<u32>,
            level: crate::game_logic::VeterancyLevel,
            metadata: crate::game_logic::HackInternetAIUpdateMetadata,
            in_ic: bool,
            contained: bool,
            alive: bool,
            neutral: bool,
            disabled_hacked: bool,
            container_subdued: bool,
            moving: bool,
            ai_state: AIState,
        }
        let hackers: Vec<HackerSnap> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                let metadata = obj.thing().template.hack_internet_ai_update?;
                let container = obj.container_id();
                // `InternetHackContain::onContaining` is an exact normal
                // Enter relationship: the source must still be an actual
                // passenger of a parsed InternetHackContain controlled by
                // the same player.  A stale `contained_by` link must not
                // manufacture auto-hacking income.
                let in_ic = container.is_some_and(|cid| {
                    self.objects.get(&cid).is_some_and(|target| {
                        internet_centers.contains(&cid)
                            && target.contained_units().contains(id)
                            && self.normal_enter_controller_matches(obj, target)
                    })
                });
                let c_subdued = container
                    .and_then(|cid| self.objects.get(&cid))
                    .is_some_and(|object| object.status.disabled_subdued);
                Some(HackerSnap {
                    id: *id,
                    birth: std::sync::Arc::downgrade(&obj.visual_draw_identity_token),
                    team: obj.team,
                    owner_player_id: obj.owner_player_id,
                    level: obj.experience.level,
                    metadata,
                    in_ic,
                    contained: container.is_some_and(|cid| {
                        self.objects
                            .get(&cid)
                            .is_some_and(|target| target.contained_units().contains(id))
                    }),
                    alive: obj.is_alive(),
                    neutral: obj.team == Team::Neutral,
                    disabled_hacked: obj.status.disabled_hacked,
                    container_subdued: c_subdued,
                    moving: obj.status.moving,
                    ai_state: obj.ai_state().clone(),
                })
            })
            .collect();

        let live: std::collections::HashSet<ObjectId> = hackers.iter().map(|h| h.id).collect();
        let stale: Vec<ObjectId> = self
            .hacker_income
            .tracked_keys()
            .into_iter()
            .filter(|id| !live.contains(id))
            .collect();
        for id in stale {
            self.hacker_income.forget(id);
        }

        for h in &hackers {
            // Earlier hacker XP/upgrade callbacks can synchronously remove or
            // replace a later Object with the same ID. Retain this snapshot's
            // identity and never deposit or award against a replacement.
            if !self.objects.get(&h.id).is_some_and(|object| {
                h.birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.visual_draw_identity_token,
                ))
            }) {
                continue;
            }
            if !h.alive {
                self.hacker_income.forget(h.id);
                continue;
            }
            // Internet Center residual: auto-start hacking when contained.
            // C++ `onSubdualChange` idles occupants while DISABLED_SUBDUED;
            // do not re-enter HACK_INTERNET until the center clears.
            if h.in_ic && h.container_subdued {
                self.hacker_income.stop_hacking(h.id);
            } else if h.in_ic
                && h.ai_state != AIState::Exiting
                && is_legal_hacker_income_source(h.alive, h.neutral, h.disabled_hacked)
            {
                if !self.hacker_income.is_hacking(h.id) {
                    let unpack_frames =
                        crate::game_logic::host_hacker_income::vary_hacker_pack_unpack_frames(
                            h.metadata.unpack_time_frames,
                            h.metadata.pack_unpack_variation_factor,
                            &self.logic_random,
                        );
                    self.hacker_income.ensure_internet_center_hacking(
                        h.id,
                        frame,
                        unpack_frames,
                        h.metadata.cash_update_delay_frames(true),
                    );
                }
            }
            // C++ aiDoCommand PACKING: any new move/attack command leaves HACK_INTERNET.
            if !h.in_ic
                && self.hacker_income.is_hacking(h.id)
                && (h.moving
                    || !matches!(
                        h.ai_state,
                        AIState::Idle | AIState::Docked | AIState::Garrisoned
                    ))
            {
                self.hacker_income.stop_hacking(h.id);
                continue;
            }
            // If no longer in IC and never field-started, keep active only if
            // still marked hacking (field residual). Leaving IC mid-hack continues
            // at field interval (C++ uses getCashUpdateDelay each cycle).
            if !self.hacker_income.is_hacking(h.id) {
                continue;
            }
            if !is_legal_hacker_income_source(h.alive, h.neutral, h.disabled_hacked) {
                // C++: DISABLED_HACKED skips deposit but stays in HACK_INTERNET state.
                continue;
            }
            let amount = h.metadata.cash_amount_for_level(h.level);
            let interval = h.metadata.cash_update_delay_frames(h.contained);
            let deposited = self
                .hacker_income
                .try_deposit(h.id, frame, amount, interval, h.in_ic);
            if deposited == 0 {
                continue;
            }
            let owner_player_id = self.player_owner_for_event(h.owner_player_id, h.team);
            if let Some(player_id) = owner_player_id {
                if let Some((player, economy_events)) =
                    self.player_and_economy_events_mut(player_id)
                {
                    player.credit_supplies(deposited, economy_events);
                    player.add_money_earned(deposited);
                }
            }
            // HackInternetAIUpdate::doCashUpdate calls the normal Experience
            // tracker, including receiving-world Veterancy Upgrade callbacks.
            // Keep the exact authored XP amount; pass this world's interpreter
            // when present so callbacks cannot fall through to another session.
            let xp_award = if self.session_scripts.is_some() {
                self.with_script_execution(|interpreter, world| {
                    world.award_experience_with_effects_and_interpreter(
                        h.id,
                        h.metadata.xp_per_cash_update,
                        Some(interpreter),
                        effects,
                    )
                })
            } else {
                None
            };
            if let Some(result) = xp_award {
                result?;
            } else {
                self.award_experience_with_effects_and_interpreter(
                    h.id,
                    h.metadata.xp_per_cash_update,
                    None,
                    effects,
                )?;
            }
            // The promotion callback may mutate this object or its container.
            // C++ rereads both before deciding visibility and text placement.
            let Some((position, team, owner, stealthed, detected, container)) = self
                .objects
                .get(&h.id)
                .filter(|object| {
                    h.birth.ptr_eq(&std::sync::Arc::downgrade(
                        &object.visual_draw_identity_token,
                    ))
                })
                .map(|object| {
                    let container = object
                        .container_id()
                        .and_then(|id| self.objects.get(&id))
                        .map(|container| {
                            let geometry = *container.geometry_info();
                            let (width, depth) = if geometry.authored {
                                (geometry.major_radius, geometry.minor_radius)
                            } else {
                                (
                                    container.thing().geometry.radius,
                                    container.thing().geometry.radius,
                                )
                            };
                            (
                                container.team,
                                container.owner_player_id,
                                container.status.stealthed,
                                container.status.detected,
                                width,
                                depth,
                                container.thing().template.contain_module.kind
                                    == crate::game_logic::ContainModuleKind::InternetHack,
                            )
                        });
                    (
                        object.get_position(),
                        object.team,
                        object.owner_player_id,
                        object.status.stealthed,
                        object.status.detected,
                        container,
                    )
                })
            else {
                continue;
            };
            let owner_local = self
                .player_owner_for_event(owner, team)
                .map(|pid| self.is_local_player(pid))
                .unwrap_or(false);
            let (container_stealthed, container_detected, container_local, width, depth, in_ic) =
                container.map_or(
                    (false, false, false, 0.0, 0.0, false),
                    |(team, owner, stealth, detected, width, depth, in_ic)| {
                        (
                            stealth,
                            detected,
                            self.player_owner_for_event(owner, team)
                                .map(|pid| self.is_local_player(pid))
                                .unwrap_or(false),
                            width,
                            depth,
                            in_ic,
                        )
                    },
                );
            use crate::game_logic::host_hacker_income::{
                internet_center_floating_text_scatter, should_display_hacker_floating_cash,
            };
            let show = draw_icon_ui && should_display_hacker_floating_cash(
                stealthed,
                detected,
                owner_local,
                container.is_some(),
                container_stealthed,
                container_detected,
                container_local,
            );
            if show {
                let mut float_pos = position;
                if container.is_some() {
                    let (dx, dz) = internet_center_floating_text_scatter(
                        h.id.0.wrapping_add(frame),
                        width,
                        depth,
                    );
                    float_pos.x += dx;
                    float_pos.z += dz;
                    self.hacker_income.record_ic_scatter();
                }
                self.hacker_income.record_floating_text(
                    crate::game_logic::host_hacker_income::HostHackerFloatingText::new(
                        h.id, float_pos, deposited, frame, in_ic,
                    ),
                );
            } else {
                self.hacker_income.record_floating_text_suppressed();
            }
            // C++ HackInternetAIUpdate::doCashUpdate UnitCashPing (object ID), even
            // when floating text is suppressed.
            self.queue_resolved_per_unit_sound(
                h.id,
                crate::game_logic::host_hacker_income::HACKER_UNIT_CASH_PING_AUDIO,
                true,
                false,
                None,
                150,
            );
        }

        Ok(())
    }

    /// Residual field command: start HackInternet for selected hacker unit(s).
    /// C++ `hackInternet()` enters UNPACKING then HACK_INTERNET cash delay.
    pub fn start_hacker_internet_hack(
        &mut self,
        hacker_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.start_hacker_internet_hack_with_effects(
            hacker_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn start_hacker_internet_hack_with_effects(
        &mut self,
        hacker_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_hacker_income::is_legal_hacker_income_source;
        if self.hacker_income.is_hacking(hacker_id) {
            return Ok(false);
        }
        let frame = self.frame;
        let Some(obj) = self.objects.get(&hacker_id) else {
            return Ok(false);
        };
        let Some(metadata) = obj.thing().template.hack_internet_ai_update else {
            return Ok(false);
        };
        if !is_legal_hacker_income_source(
            obj.is_alive(),
            obj.team == Team::Neutral,
            obj.status.disabled_hacked,
        ) {
            return Ok(false);
        }
        let unpack_frames =
            crate::game_logic::host_hacker_income::vary_hacker_pack_unpack_frames(
                metadata.unpack_time_frames,
                metadata.pack_unpack_variation_factor,
                &self.logic_random,
            );
        self.hacker_income.start_hacking(
            hacker_id,
            frame,
            unpack_frames,
            metadata.cash_update_delay_frames(false),
        );
        let should_idle = if let Some(obj) = self.objects.get_mut(&hacker_id) {
            obj.set_status_moving(false);
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.ai_state() != AIState::Idle
        } else {
            false
        };
        if should_idle {
            self.set_ai_state_decision_aware_with_effects(hacker_id, AIState::Idle, effects)?;
        }
        self.leftover_sa_set_pack_model(hacker_id, true, false, false);
        self.queue_resolved_per_unit_sound(
            hacker_id,
            crate::game_logic::host_hacker_income::HACKER_UNIT_UNPACK_AUDIO,
            true,
            false,
            None,
            150,
        );
        Ok(true)
    }

    /// C++ `HackInternetAIUpdate::aiDoCommand`: PACKING on any new command.
    pub fn stop_hacker_internet_hack(&mut self, hacker_id: ObjectId) {
        self.hacker_income.stop_hacking(hacker_id);
    }

    fn tick_hacker_pack_phases(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_hacker_income::PendingHackerCommand;
        let frame = self.frame;
        let ids = self.hacker_income.tracked_pack_ids();
        let mut replay = Vec::new();
        for id in ids {
            if self.hacker_income.finish_unpack_if_due(id, frame) {
                self.leftover_sa_set_pack_model(id, false, false, true);
            }
            if let Some(pending) = self.hacker_income.take_finished_pack(id, frame) {
                self.leftover_sa_set_pack_model(id, false, false, false);
                replay.push((id, pending));
            }
        }
        for (id, (pending, source)) in replay {
            // C++ `m_pendingCommand.reconstitute(parms)` re-issues the held
            // command with its original `AICommandParms` source; replaying
            // every move through the player path would stamp CMD_FROM_PLAYER
            // and player-clip AI/script goals.
            use crate::game_logic::host_command_button_hunt::{
                HUNT_CMD_FROM_PLAYER, HUNT_CMD_FROM_SCRIPT,
            };
            match pending {
                PendingHackerCommand::MoveTo(destination) => {
                    if source == HUNT_CMD_FROM_PLAYER {
                        let _ = self.unit_command_move_to(id, destination);
                    } else if source == HUNT_CMD_FROM_SCRIPT {
                        let _ = self.unit_command_script_move_to(id, destination);
                    } else {
                        self.unit_command_ai_move_to(id, destination);
                    }
                }
                PendingHackerCommand::Attack(target_id) => {
                    if source == HUNT_CMD_FROM_PLAYER {
                        self.unit_command_attack_with_effects(id, target_id, effects)?;
                    } else if source == HUNT_CMD_FROM_SCRIPT {
                        self.unit_command_script_attack_with_effects(id, target_id, effects)?;
                    } else {
                        self.unit_command_ai_attack_with_effects(id, target_id, effects)?;
                    }
                }
                PendingHackerCommand::AiIdle => {
                    self.unit_command_ai_idle_owned_with_effects(id, effects)?;
                }
                PendingHackerCommand::Stop => {
                    if let Some(unit) = self.objects.get_mut(&id) {
                        unit.stop(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                    }
                    self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, effects)?;
                }
            }
        }

        Ok(())
    }

    /// America Supply Drop Zone residual: OCL interval queues cargo DeliverPayload.
    ///
    /// Retail FactionBuilding.ini AmericaSupplyDropZone:
    /// MinDelay/MaxDelay=120000 ms → 3600 logic frames @ 30 FPS,
    /// OCL_AmericaSupplyDropZoneCrateDrop → AmericaJetCargoPlane DeliverPayload
    /// with 6× SupplyDropZoneCrate @ $250 (+25 each with Upgrade_AmericaSupplyLines).
    ///
    /// Host residual: when OCL is due, queue a cargo flight (approach delay), then
    /// [`Self::update_deliver_payloads`] spawns crates and credits BuildingPickup cash.
    /// Fail-closed: not full CreateAtEdge aircraft Object / parachute fall physics.
    pub(in super::super) fn update_supply_drop_zone_drops(&mut self) {
        use crate::game_logic::host_deliver_payload::{
            HostDeliverPayloadKind, SUPPLY_DROP_CARGO_APPROACH_AUDIO,
            SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE, SUPPLY_DROP_PAYLOAD_TEMPLATE,
        };
        use crate::game_logic::host_supply_drop_zone::{
            is_legal_supply_drop_zone_income_source, is_supply_drop_zone_template,
        };

        let frame = self.frame;
        let zones: Vec<(ObjectId, Team, Option<u32>, Vec3, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.get_template().legacy_traits_for_name(&obj.template_name).map_or_else(
                    || is_supply_drop_zone_template(&obj.template_name),
                    |traits| traits.supply_drop_zone,
                ) {
                    return None;
                }
                let is_neutral = obj.team == Team::Neutral;
                if !is_legal_supply_drop_zone_income_source(
                    obj.is_alive(),
                    obj.is_constructed() && !obj.status.under_construction,
                    is_neutral,
                ) {
                    return None;
                }
                // C++ Object::isDisabled — under_construction already filtered.
                Some((
                    *id,
                    obj.team,
                    obj.owner_player_id,
                    obj.get_position(),
                    obj.is_disabled(),
                ))
            })
            .collect();

        // Forget destroyed zones so re-builds reschedule cleanly.
        let live: std::collections::HashSet<ObjectId> =
            zones.iter().map(|(id, _, _, _, _)| *id).collect();
        let stale: Vec<ObjectId> = self
            .supply_drop_zones
            .next_drop_keys()
            .into_iter()
            .filter(|id| !live.contains(id))
            .collect();
        for id in stale {
            self.supply_drop_zones.forget(id);
            self.host_deliver_payloads.cancel_for_source(id);
        }

        for (zone_id, team, object_owner, pos, disabled) in zones {
            // C++ OCLUpdate.cpp:102-106 — freeze m_nextCreationFrame, do not create.
            if disabled {
                self.supply_drop_zones.freeze_timer(zone_id);
                continue;
            }
            if !self.supply_drop_zones.try_start_flight(zone_id, frame) {
                continue;
            }

            // Prefer retail crate template; residual TestSupplyDropZoneCrate otherwise.
            let payload_template = if self.templates.contains_key(SUPPLY_DROP_PAYLOAD_TEMPLATE) {
                SUPPLY_DROP_PAYLOAD_TEMPLATE.to_string()
            } else {
                self.ensure_residual_supply_drop_crate_template();
                SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string()
            };

            let mission_id = self.host_deliver_payloads.queue_for_owner(
                HostDeliverPayloadKind::SupplyDropZoneCrate,
                zone_id,
                team,
                self.player_owner_for_event(object_owner, team),
                pos,
                frame,
                payload_template,
            );

            self.queue_audio_event(
                AudioEventRequest::new(SUPPLY_DROP_CARGO_APPROACH_AUDIO)
                    .with_object(zone_id)
                    .with_position(pos)
                    .with_priority(120),
            );
            let _ = self.combat_particles.spawn(
                CombatParticleKind::WeaponMuzzleFlash,
                pos,
                frame,
                Some(zone_id),
                None,
            );

            log::info!(
                "Host SupplyDropZone cargo DeliverPayload mission {} queued at {:?} (frame={})",
                mission_id,
                pos,
                frame
            );
        }
    }

    /// Ensure residual SupplyDropZoneCrate template for cargo DeliverPayload path.
    pub(in super::super) fn ensure_residual_supply_drop_crate_template(&mut self) {
        use crate::game_logic::host_deliver_payload::SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE;
        if self
            .templates
            .contains_key(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE)
        {
            return;
        }
        let mut t = ThingTemplate::new(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE);
        t.add_kind_of(KindOf::Resource)
            .add_kind_of(KindOf::Selectable)
            .set_health(1.0)
            .set_cost(0, 0);
        t.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Cylinder,
            is_small: true,
            height: crate::game_logic::host_money_crate::MONEY_CRATE_GEOMETRY_HEIGHT,
            major_radius: crate::game_logic::host_money_crate::MONEY_CRATE_GEOMETRY_MAJOR_RADIUS,
            minor_radius: crate::game_logic::host_money_crate::MONEY_CRATE_GEOMETRY_MINOR_RADIUS,
            authored: true,
        };
        self.templates
            .insert(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string(), t);
    }
}

#[cfg(test)]
#[path = "nullable_controller_owner_tests.rs"]
mod nullable_controller_owner_tests;

impl GameLogic {
    pub(crate) fn update_hacker_income(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_hacker_income_with_effects(&mut Default::default())
    }
}
