//! Host objects `impl GameLogic` — `resources_income`.
//! player resources, deposits, hacker, supply drop. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::super::*;

use crate::game_logic::host_hacker_income::{
    HACKER_UNIT_CASH_PING_AUDIO, HostHackerFloatingText, internet_center_floating_text_scatter,
    is_legal_hacker_income_source, vary_hacker_pack_unpack_frames,
};
use crate::game_logic::host_oil_derrick::{
    AutoDepositValues, HostAutoDepositFloatingText, LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
    OIL_DERRICK_FLOATING_TEXT_SCATTER_SCALE, OIL_DERRICK_SUPPLY_LINES_BOOST,
    OIL_DERRICK_SUPPLY_LINES_UPGRADE, auto_deposit_upgraded_supply_boost, auto_deposit_values,
    should_display_stealthed_floating_cash,
};
use crate::game_logic::{ActorHandle, HackInternetAIUpdateMetadata, ScriptPresentationEffects};

#[derive(Clone, Copy, PartialEq)]
enum DepositSource {
    Market,
    Derrick,
}

impl DepositSource {
    fn for_object(obj: &Object) -> Option<Self> {
        use crate::game_logic::Role;
        if obj.plays(Role::OilDerrick) {
            Some(Self::Derrick)
        } else if obj.is_kind_of(KindOf::FSBlackMarket)
            || obj.plays(Role::BlackMarket)
            || obj.plays(Role::FakeBlackMarket)
        {
            Some(Self::Market)
        } else {
            None
        }
    }

    fn values(self, obj: &Object) -> AutoDepositValues {
        use crate::game_logic::host_black_market::legacy_black_market_auto_deposit_values;
        let fallback = match self {
            Self::Derrick => LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
            Self::Market => legacy_black_market_auto_deposit_values(
                !obj.plays(crate::game_logic::Role::FakeBlackMarket),
            ),
        };
        auto_deposit_values(obj.get_template(), fallback)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum HackLocation {
    Field,
    InternetCenter,
    LeavingCenter,
}

/// Commands and containment are sampled together before promotion callbacks.
/// A disabled hacker misses the deposit but keeps the pending schedule.
enum HackerAction {
    Forget,
    Stop,
    Earn {
        location: HackLocation,
        interval: u32,
        amount: u32,
    },
}

struct HackerTurn {
    actor: ActorHandle,
    owner: Option<u32>,
    metadata: HackInternetAIUpdateMetadata,
    action: HackerAction,
}

impl HackerTurn {
    fn sample(world: &GameLogic, obj: &Object) -> Option<Self> {
        let metadata = obj.thing().template.powers.hack_internet_ai_update?;
        let actor = world.objects.handle(obj.id)?;
        let carrier = obj
            .container_id()
            .and_then(|id| world.objects.get_registered(&id));
        // A stale contained_by link does not convey a seat or start hacking.
        let seat = carrier.filter(|c| c.contained_unit_ids().contains(&obj.id));
        let center = seat.filter(|c| {
            let module = &c.thing().template.transport.contain_module;
            module.kind == ContainModuleKind::InternetHack
                && module.admission == crate::game_logic::ContainAdmission::MoneyHackerOnly
                && c.is_alive()
                && c.is_constructed()
                && !c.status.under_construction
                && !c.status.sold
                && world.normal_enter_controller_matches(obj, c)
        });
        let action = if !obj.is_alive() {
            HackerAction::Forget
        } else if center.is_some_and(|c| c.status.disabled.subdued)
            || (center.is_none()
                && (obj.status.moving
                    || !matches!(
                        obj.ai_state(),
                        AIState::Idle | AIState::Docked | AIState::Garrisoned
                    )))
        {
            HackerAction::Stop
        } else if !is_legal_hacker_income_source(
            true,
            obj.team == Team::Neutral,
            obj.status.disabled.hacked,
        ) {
            return None;
        } else {
            HackerAction::Earn {
                location: match center {
                    None => HackLocation::Field,
                    Some(_) if obj.ai_state() == AIState::Exiting => HackLocation::LeavingCenter,
                    Some(_) => HackLocation::InternetCenter,
                },
                interval: metadata.cash_update_delay_frames(seat.is_some()),
                amount: metadata.cash_amount_for_level(obj.veterancy.experience.level),
            }
        };
        Some(Self {
            actor,
            owner: obj.owner_player_id,
            metadata,
            action,
        })
    }
}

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
        self.player_owner_for_event(object.owner_player_id)
    }

    /// A deferred event retains its exact controller identity. NULL and a
    /// retired controller cannot resolve to another same-faction Player.
    pub(in super::super) fn player_owner_for_event(
        &self,
        owner_player_id: Option<u32>,
    ) -> Option<u32> {
        owner_player_id.filter(|id| self.roster.players.contains_key(id))
    }

    /// BuildAssistant retains UNDER_CONSTRUCTION on instant structures.
    /// Only the explicit Player completion operation admits their power; full
    /// factory HP/percent during ordinary onCreate does not establish completion.
    pub(super) fn object_contributes_power(object: &Object) -> bool {
        // Object::~Object removes the Team contribution, after onDie/onDelete.
        // The resource phase can run in between while the actor is still installed.
        object.is_constructed() || object.work.construction.power_admitted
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
        } else if object.get_template().power_plant.energy_production.is_none()
            && (object.work.production.power_provided != 0 || object.work.production.power_consumed != 0)
        {
            // Older templates can still have power from BuildingData defaults.
            // Preserve their derived totals until those defaults are migrated.
            let totals = self.power_totals_for_player(owner);
            if let Some(player) = self.roster.players.get_mut(&owner) {
                Self::apply_derived_power(player, totals, self.timing.frame);
            }
        }
    }

    pub(super) fn omit_disabled_production_from_grid(object: &Object) -> bool {
        object.has_disabled_type()
            && object
                .get_template()
                .power_plant.energy_production
                .unwrap_or(object.work.production.power_provided)
                > 0
    }

    fn accumulate_object_power(produced: &mut i32, consumed: &mut i32, object: &Object) {
        // Object::friend_adjustPowerForPlayer excludes disabled producers.
        // Persisted production already includes any Overcharge bonus.
        if !Self::omit_disabled_production_from_grid(object) {
            *produced = produced.saturating_add(object.work.production.power_provided);
        }
        *consumed = consumed.saturating_add(object.work.production.power_consumed.abs());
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
        for player in self.roster.players.values_mut() {
            player.power_produced = 0;
            player.power_consumed = 0;
        }
        // Read each Object once and keep the saturating fold in registration
        // order for each individual controller, including same-faction Players.
        for object in self.objects.registered_values() {
            if object.work.production.power_provided == 0 && object.work.production.power_consumed == 0 {
                continue;
            }
            if Self::object_contributes_power(object)
                && let Some(player) = object
                    .owner_player_id
                    .and_then(|id| self.roster.players.get_mut(&id))
            {
                Self::accumulate_object_power(
                    &mut player.power_produced,
                    &mut player.power_consumed,
                    object,
                );
            }
        }
        for player in self.roster.players.values_mut() {
            Self::apply_derived_power(
                player,
                (player.power_produced, player.power_consumed),
                self.timing.frame,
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
        for player in self.roster.players.values_mut() {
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
                .and_then(|id| self.roster.players.get_mut(&id))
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
            self.roster.players.keys().map(|&id| (id, Default::default())).collect();
        for object in self.objects.registered_values() {
            let Some(totals) = object.owner_player_id.and_then(|id| totals.get_mut(&id)) else {
                continue;
            };
            let constructed = Self::object_contributes_power(object);
            if constructed {
                let (produced, consumed) = &mut totals.tick;
                Self::accumulate_object_power(produced, consumed, object);
            }
            if saved_team(object.id).is_some() && object.get_template().power_plant.energy_production.is_some() {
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
        for (id, player) in &mut self.roster.players {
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
            player.refresh_energy_projection_at(self.timing.frame);
        }
    }

    pub(super) fn record_power_projection(&mut self, player_id: u32) {
        if let Some(player) = self.roster.players.get(&player_id) {
            self.events.economy_events.record(
                player_id,
                player.resources.supplies,
                player.power_available,
            );
        }
    }

    pub(in super::super) fn update_player_resources(&mut self, _dt: f32) {
        self.rebuild_player_power();
        for player in self.roster.players.values() {
            self.events.economy_events.record(
                player.id,
                player.resources.supplies,
                player.power_available,
            );
        }
    }

    // Construction and neutrality only gate payment. The timer keeps running.
    pub(in crate::game_logic) fn market_income_source(obj: &Object) -> bool {
        DepositSource::for_object(obj) == Some(DepositSource::Market) && obj.is_alive()
    }

    #[cfg(test)]
    pub(in super::super) fn update_black_market_deposits(&mut self) {
        let ids: Vec<_> = self
            .objects
            .registered_values()
            .filter(|o| Self::market_income_source(o))
            .map(|o| o.id)
            .collect();
        self.update_market_deposits_for(&ids);
    }

    pub(in crate::game_logic) fn update_market_deposits_for(&mut self, ids: &[ObjectId]) {
        let objects = &self.objects;
        let income = &mut self.economy.income;
        income.black_markets.retain_sources(|id| {
            if objects
                .get_registered(id)
                .is_some_and(Self::market_income_source)
            {
                return true;
            }
            // Discard shared capture state with the retired market.
            income.oil_derricks.forget(*id);
            false
        });
        for &id in ids {
            self.update_auto_deposit(id, DepositSource::Market);
        }
    }

    fn update_auto_deposit(&mut self, id: ObjectId, source: DepositSource) {
        let Some(obj) = self.objects.get_registered(&id) else {
            return;
        };
        // GameLogic.cpp checks the disabled mask before invoking the module.
        // Construction blocks payment inside the module, after the clock advances.
        if !obj.is_alive() || obj.has_disabled_type() {
            return;
        }
        let values = source.values(obj);
        let frame = self.timing.frame;
        let interval = values.deposit_interval_frames;
        let income = &mut self.economy.income;
        let due = match source {
            DepositSource::Market => income.black_markets.ensure_scheduled(id, frame, interval),
            DepositSource::Derrick => income.oil_derricks.ensure_scheduled(id, frame, interval),
        };
        if frame < due {
            return;
        }
        // AutoDepositUpdate.cpp:126-141 arms eligibility and advances the
        // clock before checking whether the structure can pay this interval.
        if source == DepositSource::Market && values.initial_capture_bonus > 0 {
            income.oil_derricks.arm_capture_bonus(id);
        }
        if obj.team == Team::Neutral
            || values.deposit_amount <= 0
            || !obj.is_constructed()
            || self.player_owner_for_host_object(obj).is_none()
        {
            let income = &mut self.economy.income;
            match source {
                DepositSource::Market => income.black_markets.try_deposit(id, frame, interval, 0),
                DepositSource::Derrick => {
                    income.oil_derricks.try_deposit(id, frame, interval, 0, 0)
                }
            };
            return;
        }
        self.pay_auto_deposit(id, source, values);
    }

    /// AutoDepositUpdate.cpp:126-172. The authored base drives the score,
    /// the boosted amount drives text, and ActualMoney gates the credit.
    fn pay_auto_deposit(&mut self, id: ObjectId, source: DepositSource, values: AutoDepositValues) {
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        let owner = self.player_owner_for_host_object(obj);
        let player = owner.and_then(|pid| self.roster.players.get(&pid));
        let legacy = match source {
            DepositSource::Market => None,
            DepositSource::Derrick => Some((
                OIL_DERRICK_SUPPLY_LINES_UPGRADE,
                OIL_DERRICK_SUPPLY_LINES_BOOST as i32,
            )),
        };
        let boost = auto_deposit_upgraded_supply_boost(obj.get_template(), legacy, |name| {
            player.is_some_and(|p| p.has_unlocked_upgrade(name))
        });
        // AutoDepositUpdate.cpp:143-149 passes the signed sum to
        // Money::deposit(UnsignedInt). The score uses the positive base
        // even when the upgrade cancels the entire payment.
        let amount = values.deposit_amount.wrapping_add(boost);
        let cash = if values.actual_money {
            amount.max(0) as u32
        } else {
            0
        };
        let frame = self.timing.frame;
        let interval = values.deposit_interval_frames;
        let visible = amount > 0 && self.income_visible(obj);
        let scatter = visible && obj.is_kind_of(KindOf::Structure);
        let mut position = obj.get_position();
        // AutoDepositUpdate.cpp:151-187 draws before the icon gate in
        // InGameUI::addFloatingText. Hidden stealth income skips both draws.
        if scatter {
            let geometry = obj.geometry_info();
            let width = (geometry.major_radius * OIL_DERRICK_FLOATING_TEXT_SCATTER_SCALE) as i32;
            let depth = (geometry.minor_radius * OIL_DERRICK_FLOATING_TEXT_SCATTER_SCALE) as i32;
            let random = &mut self.view.session_view.client_random;
            position.x += random.next_int(-width, width) as f32;
            position.z += random.next_int(-depth, depth) as f32;
        }
        let text = (visible && self.get_draw_icon_ui()).then(|| {
            let color = player.map_or((200, 200, 200), |p| p.color_rgb);
            HostAutoDepositFloatingText::new(id, position, amount as u32, color, frame, false)
        });
        // Even zero and display-only payments must advance the deadline.
        let income = &mut self.economy.income;
        let deposited = match source {
            DepositSource::Market => income.black_markets.try_deposit(id, frame, interval, cash),
            DepositSource::Derrick => {
                let bonus = (boost.max(0) as u32).min(cash);
                let paid = income
                    .oil_derricks
                    .try_deposit(id, frame, interval, cash, bonus);
                #[cfg(test)]
                {
                    let total = &mut self.observations.support.supply_lines_bonus_cash_total;
                    *total = total.saturating_add(bonus.min(paid));
                }
                paid
            }
        };
        if values.actual_money
            && let Some((player, events)) =
                owner.and_then(|id| self.player_and_economy_events_mut(id))
        {
            if amount < 0 {
                // Money.cpp:45-58 still requests the deposit sound and adds
                // modulo 2^32. Keep that cast out of positive income totals.
                events.record_money_audio(
                    player.id,
                    crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
                );
                player.apply_supply_gain(amount as u32, events);
            } else {
                player.credit_supplies(deposited, events);
            }
            player.add_money_earned(values.deposit_amount as u32);
        }
        if amount > 0 {
            let display = match source {
                DepositSource::Market => self.economy.income.black_markets.display(),
                DepositSource::Derrick => self.economy.income.oil_derricks.display(),
            };
            display.periodic(text, scatter);
        }
    }

    pub(in crate::game_logic) fn initialize_auto_deposit(&mut self, id: ObjectId) {
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        let Some(source) = DepositSource::for_object(obj) else {
            return;
        };
        let interval = source.values(obj).deposit_interval_frames;
        let income = &mut self.economy.income;
        income.black_markets.forget(id);
        income.oil_derricks.forget(id);
        let due = self.timing.frame.saturating_add(interval);
        match source {
            DepositSource::Market => income.black_markets.set_next_deposit(id, due),
            DepositSource::Derrick => income.oil_derricks.set_next_deposit(id, due),
        }
        if let Some(owner) = obj.owner_player_id.filter(|_| obj.team != Team::Neutral) {
            income.oil_derricks.note_non_neutral_gain(id, owner);
        }
    }

    pub(in crate::game_logic) fn auto_deposit_joined_team(&mut self, id: ObjectId) {
        // A new team under the same player is still a real membership edge.
        self.economy.income.oil_derricks.mark_neutral_owner(id);
        self.observe_auto_deposit_owner(id);
    }

    /// Player.cpp:1039-1048 and AutoDepositUpdate.cpp:96-118. Direct script
    /// captures can also arrive here without a team membership callback.
    pub(in crate::game_logic) fn observe_auto_deposit_owner(&mut self, id: ObjectId) {
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        let Some(source) = DepositSource::for_object(obj) else {
            return;
        };
        let income = &mut self.economy.income;
        let Some(owner) = obj
            .owner_player_id
            .filter(|owner| obj.team != Team::Neutral && self.roster.players.contains_key(owner))
        else {
            income.oil_derricks.mark_neutral_owner(id);
            return;
        };
        if !income.oil_derricks.note_non_neutral_gain(id, owner) {
            return;
        }
        // Reset before testing eligibility, even when InitialCaptureBonus is zero.
        let values = source.values(obj);
        let due = self
            .timing
            .frame
            .saturating_add(values.deposit_interval_frames);
        let bonus = values.initial_capture_bonus.max(0) as u32;
        match source {
            DepositSource::Market => {
                income.black_markets.set_next_deposit(id, due);
                if !income.oil_derricks.take_capture_bonus(id, bonus) {
                    return;
                }
            }
            DepositSource::Derrick => {
                income.oil_derricks.set_next_deposit(id, due);
                if income.oil_derricks.try_capture_bonus(id, bonus) == 0 {
                    return;
                }
            }
        }
        let pos = obj.get_position();
        if let Some((player, events)) = self.player_and_economy_events_mut(owner) {
            player.credit_supplies(bonus, events);
            player.add_money_earned(bonus);
            let color = player.color_rgb;
            if self.get_draw_icon_ui() {
                let income = &mut self.economy.income;
                let display = match source {
                    DepositSource::Market => income.black_markets.display(),
                    DepositSource::Derrick => income.oil_derricks.display(),
                };
                display.push(HostAutoDepositFloatingText::new(
                    id,
                    pos,
                    bonus,
                    color,
                    self.timing.frame,
                    true,
                ));
            }
        }
    }

    #[cfg(test)]
    pub(in super::super) fn update_oil_derrick_deposits(&mut self) {
        let derrick_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                obj.plays(crate::game_logic::Role::OilDerrick)
                    .then_some(id)
            })
            .collect();
        self.update_oil_derrick_deposits_for(&derrick_ids);
    }

    pub(in super::super) fn update_oil_derrick_deposits_for(&mut self, derrick_ids: &[ObjectId]) {
        self.economy.income.oil_derricks.retain_sources(|id| {
            self.objects
                .get_registered(id)
                .is_some_and(|obj| obj.plays(crate::game_logic::Role::OilDerrick))
        });
        for &id in derrick_ids {
            self.observe_auto_deposit_owner(id);
            self.update_auto_deposit(id, DepositSource::Derrick);
        }
    }

    /// C++ `ActiveBody::onSubdualChange` passenger walk (leftover
    /// `order_all_passengers_to_idle` / `order_all_passengers_to_hack_internet`).
    pub(crate) fn flush_subdual_passenger_orders_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut idle_containers: Vec<ObjectId> = Vec::new();
        let mut hack_containers: Vec<ObjectId> = Vec::new();
        for (id, obj) in self.objects.registered() {
            if obj.status.passengers.subdual_passenger_idle {
                idle_containers.push(*id);
            }
            if obj.status.passengers.internet_center_resume_hack {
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
                    occ.targeting.target = None;
                    occ.targeting.target_location = None;
                    occ.ai_state() != AIState::Idle
                } else {
                    false
                };
                if should_idle {
                    self.set_ai_state_decision_aware_with_effects(occ_id, AIState::Idle, effects)?;
                }
                // C++ `aiIdle` leaves HACK_INTERNET (`aiDoCommand` PACKING).
                self.economy.income.hacker_income.stop_hacking(occ_id);
            }
        }
        for container_id in hack_containers {
            let Some(container) = self.objects.get_mut(&container_id) else {
                continue;
            };
            container.take_pending_internet_center_resume_hack();
            for id in container.contained_units() {
                if self
                    .objects
                    .get(&id)
                    .is_some_and(|o| o.is_kind_of(KindOf::MoneyHacker))
                    && let Some(metadata) = self.available_internet_hack(id)
                {
                    self.start_center_hacking(id, metadata);
                }
            }
        }
        Ok(())
    }

    fn start_center_hacking(&mut self, id: ObjectId, metadata: HackInternetAIUpdateMetadata) {
        let unpack = vary_hacker_pack_unpack_frames(
            metadata.unpack_time_frames,
            metadata.pack_unpack_variation_factor,
            &self.timing.logic_random,
        );
        self.economy
            .income
            .hacker_income
            .ensure_internet_center_hacking(
                id,
                self.timing.frame,
                unpack,
                metadata.cash_update_delay_frames(true),
            );
    }

    pub(crate) fn update_hacker_income_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.tick_hacker_pack_phases(effects)?;
        let draw_icons = self.get_draw_icon_ui();
        let turns: Vec<_> = self
            .objects
            .registered_values()
            .filter_map(|object| HackerTurn::sample(self, object))
            .collect();
        self.economy.income.hacker_income.retain_sources(|id| {
            self.objects
                .get_registered(id)
                .is_some_and(|o| o.thing().template.powers.hack_internet_ai_update.is_some())
        });
        for turn in turns {
            self.run_hacker_turn(turn, draw_icons, effects)?;
        }
        Ok(())
    }

    fn run_hacker_turn(
        &mut self,
        turn: HackerTurn,
        draw_icons: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Never apply a previous occupant's turn to a replacement.
        if self.objects.resolve(&turn.actor).is_none() {
            return Ok(());
        }
        let id = turn.actor.id();
        let income = &mut self.economy.income.hacker_income;
        let deposited = match turn.action {
            HackerAction::Forget => {
                income.forget(id);
                return Ok(());
            }
            HackerAction::Stop => {
                if income.is_hacking(id) {
                    income.stop_hacking(id);
                }
                return Ok(());
            }
            HackerAction::Earn {
                location,
                interval,
                amount,
            } => {
                if location == HackLocation::InternetCenter && !income.is_hacking(id) {
                    self.start_center_hacking(id, turn.metadata);
                }
                self.economy.income.hacker_income.try_deposit(
                    id,
                    self.timing.frame,
                    amount,
                    interval,
                    location != HackLocation::Field,
                )
            }
        };
        if deposited == 0 {
            return Ok(());
        }
        self.credit_income(turn.owner, deposited, deposited);

        // HackInternetAIUpdate::doCashUpdate awards XP before presentation.
        let xp = turn.metadata.xp_per_cash_update;
        let award = self.with_script_execution(|interpreter, world| {
            world.award_experience_with_effects_and_interpreter(id, xp, Some(interpreter), effects)
        });
        match award {
            Some(result) => result?,
            None => self.award_experience_with_effects_and_interpreter(id, xp, None, effects)?,
        }
        self.present_hacker_deposit(&turn.actor, deposited, draw_icons);
        Ok(())
    }

    fn income_visible(&self, object: &Object) -> bool {
        let local = self
            .player_owner_for_host_object(object)
            .is_some_and(|owner| self.is_local_player(owner));
        should_display_stealthed_floating_cash(
            object.status.stealthed,
            object.status.detected,
            local,
        )
    }

    fn present_hacker_deposit(&mut self, actor: &ActorHandle, amount: u32, draw_icons: bool) {
        // Promotion can replace the actor, transfer ownership or eject it.
        let Some(object) = self.objects.resolve(actor) else {
            return;
        };
        let container = object.container_id().and_then(|id| self.objects.get(&id));
        let frame = self.timing.frame;
        if draw_icons
            && self.income_visible(object)
            && container.is_none_or(|c| self.income_visible(c))
        {
            let mut position = object.get_position();
            if let Some(carrier) = container {
                let geometry = carrier.geometry_info();
                let (width, depth) = if geometry.authored {
                    (geometry.major_radius, geometry.minor_radius)
                } else {
                    let radius = carrier.thing().geometry.radius;
                    (radius, radius)
                };
                let (dx, dz) = internet_center_floating_text_scatter(
                    actor.id().0.wrapping_add(frame),
                    width,
                    depth,
                );
                position += Vec3::new(dx, 0., dz);
                self.economy.income.hacker_income.record_ic_scatter();
            }
            let center = container.is_some_and(|c| {
                c.thing().template.transport.contain_module.kind == ContainModuleKind::InternetHack
            });
            self.economy
                .income
                .hacker_income
                .record_floating_text(HostHackerFloatingText::new(
                    actor.id(),
                    position,
                    amount,
                    frame,
                    center,
                ));
        } else {
            self.economy
                .income
                .hacker_income
                .record_floating_text_suppressed();
        }
        // UnitCashPing is audible even when the floating text is hidden.
        self.queue_resolved_per_unit_sound(
            actor.id(),
            HACKER_UNIT_CASH_PING_AUDIO,
            true,
            false,
            None,
            150,
        );
    }

    fn credit_income(&mut self, owner: Option<u32>, amount: u32, score: u32) {
        if amount != 0
            && let Some((player, events)) =
                owner.and_then(|id| self.player_and_economy_events_mut(id))
        {
            player.credit_supplies(amount, events);
            player.add_money_earned(score);
        }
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

    /// Check the order before replacing a route or drawing the unpack delay.
    pub(crate) fn available_internet_hack(
        &self,
        hacker_id: ObjectId,
    ) -> Option<crate::game_logic::HackInternetAIUpdateMetadata> {
        if self.economy.income.hacker_income.is_hacking(hacker_id) {
            return None;
        }
        let obj = self.objects.get(&hacker_id)?;
        let metadata = obj.thing().template.powers.hack_internet_ai_update?;
        is_legal_hacker_income_source(
            obj.is_alive(),
            obj.team == Team::Neutral,
            obj.status.disabled.hacked,
        )
        .then_some(metadata)
    }

    pub(crate) fn start_hacker_internet_hack_with_effects(
        &mut self,
        hacker_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(metadata) = self.available_internet_hack(hacker_id) else {
            return Ok(false);
        };
        let frame = self.timing.frame;
        let unpack_frames =
            crate::game_logic::host_hacker_income::vary_hacker_pack_unpack_frames(
                metadata.unpack_time_frames,
                metadata.pack_unpack_variation_factor,
                &self.timing.logic_random,
            );
        self.economy.income.hacker_income.start_hacking(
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
        self.special_ability_set_pack_model(hacker_id, true, false, false);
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
        self.economy.income.hacker_income.stop_hacking(hacker_id);
    }

    fn tick_hacker_pack_phases(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_hacker_income::PendingHackerCommand;
        let frame = self.timing.frame;
        let ids = self.economy.income.hacker_income.due_pack_ids(frame);
        let mut replay = Vec::new();
        for id in ids {
            if self.economy.income.hacker_income.finish_unpack_if_due(id, frame) {
                self.special_ability_set_pack_model(id, false, false, true);
            }
            if let Some(pending) = self.economy.income.hacker_income.take_finished_pack(id, frame) {
                self.special_ability_set_pack_model(id, false, false, false);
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

    /// America Supply Drop Zone: OCL interval queues cargo DeliverPayload.
    ///
    /// Retail FactionBuilding.ini AmericaSupplyDropZone:
    /// MinDelay/MaxDelay=120000 ms → 3600 logic frames @ 30 FPS,
    /// OCL_AmericaSupplyDropZoneCrateDrop → AmericaJetCargoPlane DeliverPayload
    /// with 6× SupplyDropZoneCrate @ $250 (+25 each with Upgrade_AmericaSupplyLines).
    ///
    /// Host residual: when OCL is due, queue a cargo flight (approach delay), then
    /// [`Self::update_deliver_payloads`] spawns crates and credits BuildingPickup cash.
    /// Fail-closed: not full CreateAtEdge aircraft Object / parachute fall physics.
    #[cfg(test)]
    pub(in super::super) fn update_supply_drop_zone_drops(&mut self) {
        self.update_supply_drop_zone_drops_with_effects(&mut Default::default());
    }

    pub(in crate::game_logic) fn prepare_supply_drop(&mut self) -> bool {
        use crate::game_logic::host_deliver_payload::{
            SUPPLY_DROP_CARGO_TRANSPORT, SUPPLY_DROP_PAYLOAD_TEMPLATE,
        };
        self.prepare_delivery_template(SUPPLY_DROP_PAYLOAD_TEMPLATE)
            && self.prepare_delivery_template(SUPPLY_DROP_CARGO_TRANSPORT)
    }

    pub(in crate::game_logic) fn bind_crate_transport(&mut self, mission: u32, plane: ObjectId) {
        let Some(object) = self.objects.get_mut(&plane) else { return };
        let pos = object.get_position();
        let Some((m, flight)) = self.economy.income.host_deliver_payloads.cargo_delivery_mut(mission) else { return };
        m.transport_object_id = Some(plane);
        let mid_drop = (m.drop_frame - m.activate_frame) as f32
            + 0.5 * (m.complete_frame - m.drop_frame) as f32;
        object.status.airborne_target = true;
        flight.edge_spawn_pos = pos;
        flight.current_pos = pos;
        flight.preferred_height = pos.y;
        flight.previous_distance = crate::game_logic::host_deliver_payload::horizontal_distance_xz(
            pos, flight.target_pos,
        );
        // Center the moving line of crates over the destination. On a
        // large map, allow the approach to finish before opening the doors.
        if mid_drop > 0. && flight.previous_distance > 0. {
            let travel = (flight.previous_distance / flight.speed_per_frame).ceil();
            let delay = (travel - mid_drop).max(0.).ceil();
            flight.speed_per_frame = flight.previous_distance / (mid_drop + delay);
            if delay > 0. {
                m.approach_delay_override = Some(m.effective_approach_delay().saturating_add(delay as u32));
                m.recompute_schedule();
            }
        }
        let heading = (flight.target_pos - pos).with_y(0.).try_normalize().unwrap_or(Vec3::Z);
        flight.dir_x = heading.x;
        flight.dir_z = heading.z;
        object.set_orientation_with_partition_owner(heading.z.p_atan2(heading.x), &mut self.partition_manager);
    }

    fn is_supply_source(obj: &Object) -> bool {
        obj.plays(crate::game_logic::Role::SupplyDropZone)
            && crate::game_logic::host_supply_drop_zone::is_legal_supply_drop_zone_income_source(
                obj.is_alive(),
                obj.is_constructed() && !obj.status.under_construction,
                obj.team == Team::Neutral,
            )
    }

    pub(in super::super) fn update_supply_drop_zone_drops_with_effects(
        &mut self, effects: &mut ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_deliver_payload::{
            CARGO_PLANE_PREFERRED_HEIGHT, HostDeliverPayloadKind, SUPPLY_DROP_CARGO_APPROACH_AUDIO,
            SUPPLY_DROP_CARGO_TRANSPORT, SUPPLY_DROP_PAYLOAD_TEMPLATE,
        };
        let frame = self.timing.frame;
        let zones: Vec<_> = self
            .objects
            .registered_values()
            .filter(|obj| Self::is_supply_source(obj))
            .map(|obj| {
                (
                    obj.id,
                    obj.team,
                    obj.owner_player_id,
                    obj.get_position(),
                    obj.is_disabled(),
                )
            })
            .collect();

        let income = &mut self.economy.income;
        income.supply_drop_zones.retain_sources(|id| {
            let live = self
                .objects
                .get_registered(&id)
                .is_some_and(Self::is_supply_source);
            if !live {
                income.host_deliver_payloads.cancel_for_source(id);
            }
            live
        });

        for (zone_id, team, object_owner, pos, disabled) in zones {
            // C++ OCLUpdate.cpp:102-106 — freeze m_nextCreationFrame, do not create.
            if disabled {
                self.economy.income.supply_drop_zones.freeze_timer(zone_id);
                continue;
            }
            if frame < self.economy.income.supply_drop_zones.ensure_scheduled(zone_id, frame)
                || !self.prepare_supply_drop()
            {
                continue;
            }
            let owner = self.player_owner_for_event(object_owner);
            let mut edge = self.closest_map_edge_point(pos);
            // A zone at the map rim needs an actual inbound run. Approach
            // across the map when the near side is too short for a pass.
            let (lo, hi) = self.world_bounds();
            if (edge - pos).with_y(0.).length() < 0.25 * (hi.x - lo.x).min(hi.z - lo.z) {
                if edge.x == lo.x || edge.x == hi.x {
                    edge.x = lo.x + hi.x - edge.x;
                } else {
                    edge.z = lo.z + hi.z - edge.z;
                }
            }
            let altitude = self.raw_terrain_ground_height_at(edge).max(pos.y) + CARGO_PLANE_PREFERRED_HEIGHT;
            let Some(plane) = self.create_object_for_owner_or_team_with_effects(
                SUPPLY_DROP_CARGO_TRANSPORT, team, owner, edge.with_y(altitude), None, effects,
            ) else { continue };
            self.economy.income.supply_drop_zones.try_start_flight(zone_id, frame);
            if let Some(o) = self.objects.get_mut(&plane) {
                o.note_producer(zone_id);
            }
            let mission_id = self.economy.income.host_deliver_payloads.queue_for_owner(
                HostDeliverPayloadKind::SupplyDropZoneCrate,
                zone_id,
                team,
                owner,
                pos,
                frame,
                SUPPLY_DROP_PAYLOAD_TEMPLATE,
            );

            self.bind_crate_transport(mission_id, plane);
            self.queue_audio_event(
                AudioEventRequest::new(SUPPLY_DROP_CARGO_APPROACH_AUDIO)
                    .with_object(plane)
                    .with_position(edge.with_y(altitude))
                    .with_priority(120),
            );
            log::info!(
                "Host SupplyDropZone cargo DeliverPayload mission {} queued at {:?} (frame={})",
                mission_id,
                pos,
                frame
            );
        }
    }

}

#[cfg(test)]
#[path = "nullable_controller_owner_tests.rs"]
mod nullable_controller_owner_tests;

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn update_hacker_income(&mut self) -> generals_sim::GameLogicResult<()> {
        let mut effects = ScriptPresentationEffects::default();
        self.flush_subdual_passenger_orders_with_effects(&mut effects)?;
        self.update_hacker_income_with_effects(&mut effects)
    }
}

#[test]
fn hacker_turn_cannot_pay_a_replacement_with_the_same_id() {
    let mut world = GameLogic::new();
    let id = ObjectId(7);
    let mut template = ThingTemplate::new("Hacker");
    template.set_health(100.0).add_kind_of(KindOf::MoneyHacker);
    template.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 0,
        pack_time_frames: 0,
        cash_update_delay_frames: 1,
        cash_update_delay_fast_frames: 1,
        regular_cash_amount: 5,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.0,
        pack_unpack_variation_factor: 0.0,
    });
    world
        .objects
        .insert(id, Object::new(template.clone(), id, Team::China));
    let stale = HackerTurn::sample(&world, &world.objects[&id]).unwrap();
    world.objects.remove(&id);
    world
        .objects
        .insert(id, Object::new(template, id, Team::China));
    world
        .economy
        .income
        .hacker_income
        .start_hacking(id, 0, 0, 1);
    world.timing.frame = 2;
    let mut effects = ScriptPresentationEffects::default();
    world.run_hacker_turn(stale, false, &mut effects).unwrap();
    assert_eq!(world.economy.income.hacker_income.cash_total(), 0);
    let live = HackerTurn::sample(&world, &world.objects[&id]).unwrap();
    world.run_hacker_turn(live, false, &mut effects).unwrap();
    assert_eq!(world.economy.income.hacker_income.cash_total(), 5);
}
