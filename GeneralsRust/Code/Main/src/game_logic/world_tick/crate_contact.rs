//! Authored MoneyCrateCollide and SalvageCrateCollide at the receiving partition contact.
use crate::game_logic::{
    AudioEventRequest, GameLogic, ObjectId, ScriptPresentationEffects, VeterancyLevel,
    host_money_crate::{HostMoneyCrateRegistry, SalvageReward},
    host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES,
};
use game_engine::common::rts::science::SCIENCE_INVALID;
use game_engine::common::system::kind_of::KindOfMask;
use generals_sim::crate_pickup::{
    AuthoredCrateCollide, MoneyCrateCollideModuleData, SalvageCrateCollideModuleData,
};

impl GameLogic {
    pub(super) fn dispatch_owned_crate_contact(
        &mut self,
        crate_id: ObjectId,
        picker_id: ObjectId,
        collides: &[AuthoredCrateCollide],
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(crate_object) = self.objects.get(&crate_id) else {
            return Ok(false);
        };
        if crate_object.status.destroyed || crate_object.status.no_collisions || self.logistics.field_operations.air_drops.guards(crate_id) {
            return Ok(false);
        }
        let Some(picker) = self.objects.get(&picker_id) else {
            return Ok(false);
        };
        let Some(player_id) = self.player_owner_for_host_object(picker) else {
            return Ok(false);
        };
        let player = &self.roster.players[&player_id];
        // CrateCollide.cpp:127–168 and SalvageCrateCollide.cpp:38–48.
        // The ground and a neutral or effectively-dead picker cannot collect.
        // Crate body health is independent of pickup eligibility.
        let kinds = picker
            .get_template()
            .draw.receiving_client_template
            .as_ref()
            .map_or_else(
                || picker.kind_of_cpp_mask(),
                |template| template.authored_kind_of_bits(),
            );
        if player.is_reserved_neutral()
            || picker.status.effectively_dead
            || (self.rules.motion_rules.enhanced() && !self.can_collect_ground_prize(picker))
            || kinds & KindOfMask::PARACHUTE.bits() != 0
        {
            return Ok(false);
        }
        let has_ai = picker.has_ai_update_interface();
        let is_structure = kinds & KindOfMask::STRUCTURE.bits() != 0;
        let crate_owner = self.player_owner_for_host_object(crate_object);
        let in_flight = if self.rules.motion_rules.enhanced() {
            self.crate_is_in_flight(crate_object)
        } else {
            // CrateCollide.cpp:151 and Thing.h:99 have no landing tolerance.
            let position = crate_object.get_position();
            position.y > self.raw_terrain_ground_height_at(position)
        };
        let some_valid = collides.iter().find(|data| {
            let base = data.base();
            let building_attempt = base.is_building_pickup && is_structure;
            (!data.is_salvage() || kinds & KindOfMask::SALVAGER.bits() != 0)
                && (has_ai || building_attempt)
                && kinds & base.required_kind_of == base.required_kind_of
                && kinds & base.forbidden_kind_of == 0
                && (building_attempt || !in_flight)
                && (!base.is_forbid_owner_player || crate_owner != Some(player_id))
                && (!base.is_human_only_pickup || player.is_human)
                && (base.pickup_science == SCIENCE_INVALID
                    || self
                        .definitions.object_content.receiving_module_content
                        .as_ref()
                        .is_some_and(|content| {
                            content
                                .science_facts()
                                .name(base.pickup_science)
                                .is_some_and(|name| player.has_unlocked_science(name))
                        }))
        });
        let Some(data) = some_valid else {
            return Ok(false);
        };

        let crate_birth = crate_object.display.visual_object_generation;
        let epoch = self.view.visual_world_epoch;
        let base = data.base();
        match data {
            AuthoredCrateCollide::Money(data) => self.pay_authored_money_crate(
                data,
                crate_id,
                picker_id,
                player_id,
                base.is_building_pickup && is_structure,
            ),
            AuthoredCrateCollide::Salvage(data) => {
                self.execute_authored_salvage_pickup(data, crate_id, picker_id, player_id, kinds);
            }
        }
        if let Some(fx) = &base.execute_fx {
            self.dispatch_fx_list_at_host_object_with_effects(fx, picker_id, None, effects);
        }
        if self.spawn_identity_matches(crate_id, crate_birth, epoch) {
            self.destroy_object_with_effects(crate_id, effects)?;
        }
        if self.get_draw_icon_ui() && self.spawn_identity_matches(crate_id, crate_birth, epoch) {
            let pos = self.objects[&crate_id].get_position();
            let view = &mut self.view.session_view;
            if let Some(animation) = view
                .definitions
                .animation_templates()
                .find(&base.execution_animation_template)
            {
                view.world_animations.admit(
                    crate::presentation_frame::PresentationWorldAnim {
                        identity: 0,
                        initial_frame: 0,
                        template: base.execution_animation_template.clone(),
                        position: pos,
                        display_time_seconds: base.execute_animation_display_time_seconds,
                        z_rise_per_second: base.execute_animation_z_rise_per_second,
                        // CrateCollide.cpp:116 passes WORLD_ANIM_FADE_ON_EXPIRE.
                        fades: true,
                        spawn_frame: self.timing.frame,
                        crate_id,
                        picker_id,
                    },
                    animation,
                    &mut view.client_random,
                );
            }
        }
        Ok(true)
    }

    fn queue_authored_crate_sound(&mut self, picker_id: ObjectId, salvage_upgrade: bool) {
        if let Some(event) = self.view.session_view.definitions.salvage_sound(salvage_upgrade) {
            let event = AudioEventRequest::new(event).with_object(picker_id);
            self.queue_audio_event(event);
        }
    }

    fn pay_authored_money_crate(
        &mut self,
        data: &MoneyCrateCollideModuleData,
        crate_id: ObjectId,
        picker_id: ObjectId,
        player_id: u32,
        building_pickup: bool,
    ) {
        let completed = &self.roster.players[&player_id].completed_upgrades;
        let enhanced = self.rules.motion_rules.enhanced();
        let definitions = &self.definitions.map_definitions.upgrade_definitions;
        let boost = if enhanced {
            // Enhanced allows a later completed row to win.
            data.upgrade_boosts.iter().find_map(|row| {
                let upgrade = definitions.find_upgrade(&row.upgrade_type)?;
                let name = upgrade.get_name().as_str();
                completed
                    .contains(name)
                    .then_some((row.amount, name == UPGRADE_AMERICA_SUPPLY_LINES))
            })
        } else {
            // MoneyCrateCollide.cpp:54-70 rechecks the same cached template
            // on every iteration, so only the first amount can ever win.
            data.upgrade_boosts.first().and_then(|row| {
                let name = self.economy.income.host_money_crates.classic_upgrade(|| {
                    let upgrade = definitions.find_upgrade(&row.upgrade_type)?;
                    Some(upgrade.get_name().as_str().to_owned())
                })?;
                completed
                    .contains(name)
                    .then_some((row.amount, name == UPGRADE_AMERICA_SUPPLY_LINES))
            })
        };
        let (boost, supply_lines) = boost.unwrap_or_default();
        let supply_lines_boost = if supply_lines { boost.max(0) as u32 } else { 0 };
        let amount = if enhanced {
            data.money_provided.saturating_add_signed(boost)
        } else {
            // MoneyCrateCollide.cpp:32-37 adds an Int to UnsignedInt.
            data.money_provided.wrapping_add_signed(boost)
        };
        self.credit_crate_cash(player_id, amount);
        self.economy.income.host_money_crates.record_authored_money_pickup(
            crate_id,
            amount,
            supply_lines_boost,
            building_pickup,
        );
        #[cfg(test)] {
        self.observations.support.supply_lines_bonus_cash_total = self
            .observations.support.supply_lines_bonus_cash_total
            .saturating_add(supply_lines_boost);
        }
        self.queue_authored_crate_sound(picker_id, false);
    }

    fn execute_authored_salvage_pickup(
        &mut self,
        data: &SalvageCrateCollideModuleData,
        crate_id: ObjectId,
        picker_id: ObjectId,
        player_id: u32,
        kinds: u128,
    ) {
        let reward = self.apply_salvage(
            picker_id,
            kinds & KindOfMask::ARMOR_SALVAGER.bits() != 0,
            kinds & KindOfMask::WEAPON_SALVAGER.bits() != 0,
            data.weapon_chance,
            data.level_chance,
            |random| {
                // SalvageCrateCollide.cpp:212–235. MoneyChance is not rolled.
                let amount = if data.minimum_money == data.maximum_money {
                    data.minimum_money
                } else {
                    random.next_int(data.minimum_money, data.maximum_money)
                };
                amount.max(0) as u32
            },
        );
        match reward {
            Some(SalvageReward::Cash(amount)) => {
                if amount > 0 {
                    self.credit_crate_cash(player_id, amount);
                    self.show_salvage_money(crate_id, picker_id, Some(player_id), amount);
                }
                self.queue_authored_crate_sound(picker_id, false);
            }
            Some(SalvageReward::Weapon | SalvageReward::Armor) => {
                self.queue_authored_crate_sound(picker_id, true)
            }
            Some(SalvageReward::Promotion) => {} // Promotion supplies its own audio.
            None => return,
        }
        if let Some(player) = self.roster.players.get_mut(&player_id) {
            player.academy_stats.record_salvage_collected();
        }
    }

    pub(in crate::game_logic) fn execute_salvage_crate_behavior(
        &mut self,
        picker_id: ObjectId,
        money_provided: u32,
    ) -> Option<SalvageReward> {
        use crate::game_logic::{
            KindOf,
            host_gamedata_lobby::{SALVAGE_LEVEL_CHANCE, SALVAGE_WEAPON_CHANCE},
        };
        let picker = self.objects.get(&picker_id)?;
        self.apply_salvage(
            picker_id,
            picker.is_kind_of(KindOf::ArmorSalvager),
            picker.is_kind_of(KindOf::WeaponSalvager),
            SALVAGE_WEAPON_CHANCE,
            SALVAGE_LEVEL_CHANCE,
            |random| {
                if money_provided > 0 {
                    money_provided
                } else {
                    crate::game_logic::host_create_crate_die::salvage_money_draw(random)
                }
            },
        )
    }

    // SalvageCrateCollide.cpp:50–96,146–171. Try upgrades in order and
    // draw only for eligible choices. Guaranteed rewards consume no draw.
    fn apply_salvage(
        &mut self,
        picker_id: ObjectId,
        armor: bool,
        weapon: bool,
        weapon_chance: f32,
        level_chance: f32,
        cash: impl FnOnce(&game_engine::common::random_value::SessionRandom) -> u32,
    ) -> Option<SalvageReward> {
        let random = &self.timing.logic_random;
        let passes = |chance| chance == 1. || random.next_real(0., 1.) < chance;
        let picker = self.objects.get_mut(&picker_id)?;
        if armor && picker.armament.upgrades.armor_crate_upgrade < 2 {
            picker.apply_salvage_armor_upgrade();
            return Some(SalvageReward::Armor);
        }
        if weapon && picker.weapon_crate_upgrade() < 2 && passes(weapon_chance) {
            picker.apply_salvage_weapon_upgrade(self.timing.frame);
            return Some(SalvageReward::Weapon);
        }
        if picker.is_trainable()
            && picker.veterancy.experience.level != VeterancyLevel::Heroic
            && passes(level_chance)
        {
            let health_bonus = self.rules.combat_rules.veterancy_health_bonus;
            self.with_object_veterancy_feedback_and_locomotors(
                picker_id,
                |picker, audio, feedback, locomotors| {
                    picker.apply_salvage_level_gain_in(
                        audio,
                        feedback,
                        Some(&health_bonus),
                        locomotors,
                    );
                },
            );
            return Some(SalvageReward::Promotion);
        }
        Some(SalvageReward::Cash(cash(random)))
    }

    pub(in crate::game_logic) fn credit_crate_cash(&mut self, player_id: u32, amount: u32) {
        if let Some((player, economy)) = self.player_and_economy_events_mut(player_id) {
            player.credit_supplies(amount, economy);
            player.add_money_earned(amount);
        }
    }

    pub(in crate::game_logic) fn show_salvage_money(
        &mut self,
        crate_id: ObjectId,
        picker_id: ObjectId,
        player_id: Option<u32>,
        amount: u32,
    ) {
        let color = player_id
            .and_then(|id| self.roster.players.get(&id))
            .map_or((200, 200, 200), |player| player.color_rgb);
        let Some(prize) = self.objects.get(&crate_id) else {
            return;
        };
        let position = prize.get_position();
        self.economy
            .income
            .host_money_crates
            .record_money_floating_text(HostMoneyCrateRegistry::salvage_money_floating_text(
                crate_id,
                picker_id,
                position,
                amount,
                self.timing.frame,
                color,
            ));
    }
}
