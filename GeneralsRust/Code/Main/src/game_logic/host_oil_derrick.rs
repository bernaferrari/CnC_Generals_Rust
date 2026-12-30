//! Host Tech Oil Derrick residual income (AutoDepositUpdate).
//!
//! Residual slice (playability):
//! - Captured `TechOilDerrick` / `*OilDerrick*` deposits cash on a fixed interval
//!   (retail CivilianBuilding.ini TechOilDerrick AutoDepositUpdate).
//! - DepositAmount residual **200**, DepositTiming residual **12000 ms → 360 frames**
//!   at 30 FPS logic.
//! - A newly constructed module starts ineligible. The first due update arms
//!   InitialCaptureBonus, which a subsequent non-neutral gain can collect once.
//! - UpgradedBoost residual: `Upgrade_AmericaSupplyLines` **+20** (C++ getUpgradedSupplyBoost).
//! - AutoDeposit floating cash text: host `+$N` at building pos + Z **10**,
//!   player color RGB + alpha **230** (presentation state, not full InGameUI draw).
//!
//! Residual STEALTHED local-player display gate (AutoDepositUpdate):
//! - If STEALTHED && !isLocallyControlled && !DETECTED → hide floating cash text.
//! - Cash still deposits; only the floating text presentation is gated.
//!
//! Residual structure geometry scatter (AutoDepositUpdate for KINDOF_STRUCTURE):
//! - Client RNG offsets floating cash text by ±0.3 × the live major/minor radii.
//!
//! Residual pack (retail CivilianBuilding.ini honesty):
//! - Body: MaxHealth **2000**, ShroudClearingRange **100**, Geometry BOX **23**/ **21**/ **30**
//! - AutoDeposit: DepositTiming **12000**ms → **360**f, DepositAmount **200**,
//!   InitialCaptureBonus **1000**, SupplyLines Boost **+20**
//! - Floating text: GUI:AddCash, Z lift **10**, alpha **230**, scatter scale **0.3**
//! - Flammable residual: FlameDamageLimit **20**, Expiration **2000**ms → **60**f,
//!   AflameDuration **5000**ms → **150**f, DamageAmount **25**, DamageDelay **500**ms → **15**f
//! - Death FX: WeaponFX_BombTruckDefaultBombDetonation / FX_BuildingDie
//!
//! - Neutral / under-construction residual-skip (C++ isNeutralControlled +
//!   construction-complete gates). EMP/subdued freeze AutoDeposit (GameLogic.cpp
//!   sleepy skip) without dropping the deposit schedule.
//! - Network deferred

use super::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Logic frames per second (host fixed step).
pub const OIL_DERRICK_LOGIC_FPS: f32 = 30.0;

/// Retail TechOilDerrick AutoDepositUpdate DepositAmount.
pub const OIL_DERRICK_DEPOSIT_AMOUNT: u32 = 200;

/// Retail DepositTiming = 12000 ms.
#[cfg(test)]
pub const OIL_DERRICK_DEPOSIT_TIMING_MS: u32 = 12000;

/// Retail DepositTiming = 12000 ms → frames at 30 FPS (parseDurationUnsignedInt).
pub const OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES: u32 = 360;

/// Retail InitialCaptureBonus.
pub const OIL_DERRICK_INITIAL_CAPTURE_BONUS: u32 = 1000;

/// Retail UpgradedBoost UpgradeType:Upgrade_AmericaSupplyLines Boost:**20**.
pub const OIL_DERRICK_SUPPLY_LINES_BOOST: u32 = 20;

/// Retail Upgrade_AmericaSupplyLines name honesty for oil derrick boost.
pub const OIL_DERRICK_SUPPLY_LINES_UPGRADE: &str = "Upgrade_AmericaSupplyLines";

/// Scalar AutoDepositUpdate module data consumed by the host residual scheduler.
/// Durations are already 30 Hz logic frames because the typed module parser
/// applies C++ `INI::parseDurationUnsignedInt` at admission time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AutoDepositValues {
    pub deposit_interval_frames: u32,
    pub deposit_amount: i32,
    pub initial_capture_bonus: i32,
    pub actual_money: bool,
}

/// Retail compatibility values for synthetic templates that predate receiving
/// module admission. Authored `AutoDepositUpdate` data always replaces these.
pub(crate) const LEGACY_OIL_DERRICK_AUTO_DEPOSIT: AutoDepositValues = AutoDepositValues {
    deposit_interval_frames: OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES,
    deposit_amount: OIL_DERRICK_DEPOSIT_AMOUNT as i32,
    initial_capture_bonus: OIL_DERRICK_INITIAL_CAPTURE_BONUS as i32,
    actual_money: true,
};

/// Read the template's authored `AutoDepositUpdateModuleData`; synthetic
/// legacy templates keep the retail residual supplied by the caller.
pub(crate) fn auto_deposit_values(
    template: &crate::game_logic::ThingTemplate,
    legacy_fallback: AutoDepositValues,
) -> AutoDepositValues {
    let Some(data) = template.authored_module_data::<
        generals_sim::object::auto_deposit_update::AutoDepositUpdateModuleData,
    >("AutoDepositUpdate") else {
        return legacy_fallback;
    };
    AutoDepositValues {
        deposit_interval_frames: data.deposit_frame,
        deposit_amount: data.deposit_amount,
        initial_capture_bonus: data.initial_capture_bonus,
        actual_money: data.is_actual_money,
    }
}

/// C++ `AutoDepositUpdate::getUpgradedSupplyBoost`: scan the authored
/// `UpgradedBoost` list in declaration order and return the first upgrade the
/// controlling player has completed. The legacy oil-derrick fallback is the
/// retail Supply Lines pair and applies only when no typed module exists.
pub(crate) fn auto_deposit_upgraded_supply_boost(
    template: &crate::game_logic::ThingTemplate,
    legacy_upgrade: Option<(&str, i32)>,
    mut has_upgrade: impl FnMut(&str) -> bool,
) -> i32 {
    if let Some(data) = template.authored_module_data::<
        generals_sim::object::auto_deposit_update::AutoDepositUpdateModuleData,
    >("AutoDepositUpdate") {
        return data
            .upgrade_boost
            .iter()
            .find_map(|pair| {
                has_upgrade(pair.upgrade_type.as_str()).then_some(pair.boost_amount)
            })
            .unwrap_or(0);
    }
    legacy_upgrade.map_or(0, |(upgrade_type, amount)| {
        if has_upgrade(upgrade_type) { amount } else { 0 }
    })
}

/// C++ AutoDepositUpdate floating text Z lift (pos.z += 10.0f). Host Y-up → Y + 10.
pub const OIL_DERRICK_FLOATING_TEXT_Z_OFFSET: f32 = 10.0;

/// Residual GameText key honesty for cash gain caption (C++ "GUI:AddCash").
pub const OIL_DERRICK_FLOATING_TEXT_ADD_CASH_KEY: &str = "GUI:AddCash";

/// Residual floating text alpha (C++ GameMakeColor(0,0,0,230) OR'd onto player color).
pub const OIL_DERRICK_FLOATING_TEXT_ALPHA: u8 = 230;

/// C++ AutoDepositUpdate structure floating-text scatter scale
/// (`getMajorRadius() * 0.3f` / `getMinorRadius() * 0.3f`).
pub const OIL_DERRICK_FLOATING_TEXT_SCATTER_SCALE: f32 = 0.3;

/// Default residual structure major/minor radius when GeometryInfo is unavailable
/// (TechOilDerrick footprint proxy).
pub const OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS: f32 = 25.0;

/// Convert residual milliseconds to logic frames @ 30 FPS.
#[cfg(test)]
pub fn oil_derrick_ms_to_frames(ms: u32) -> u32 {
    crate::game_logic::host_types::host_ms_to_frames_round_div(ms)
}

/// Residual structure floating-text scatter (C++ GameClientRandomValue
/// ± width/depth for KINDOF_STRUCTURE). Returns host XZ offset.
///
/// Uses the owned Rust stream seeded by `seed` (object_id + frame) so
/// re-query is stable and matches C++ integer client stream math
/// (`GameClientRandomValue(-width, width)` with Real→Int truncation).
///
pub fn structure_floating_text_scatter(
    seed: u32,
    major_radius: f32,
    minor_radius: f32,
) -> (f32, f32) {
    super::host_rng_residual::pure_client_structure_scatter(
        seed,
        major_radius,
        minor_radius,
        OIL_DERRICK_FLOATING_TEXT_SCATTER_SCALE,
    )
}

/// Convert deposit timing milliseconds to logic frames (30 FPS residual).
/// Matches C++ `INI::parseDurationUnsignedInt` (`INI.cpp:1693-1697`): `ceilf(ConvertDurationFromMsecsToFrames(ms))`.
pub fn deposit_interval_frames_from_ms(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * (OIL_DERRICK_LOGIC_FPS / 1000.0)).ceil() as u32
}

/// True when a template is a residual oil derrick tech building.
pub fn is_oil_derrick_template(name: &str) -> bool {
    // Every accepting form contains "derrick"; skip the allocation otherwise
    // (queried per object per frame by the GameWorld shadow refresh).
    if !name
        .as_bytes()
        .windows(7)
        .any(|w| w.eq_ignore_ascii_case(b"derrick"))
    {
        return false;
    }
    let n = name.to_ascii_lowercase();
    n.contains("oilderrick") || n.contains("oil_derrick") || n == "testoilderrick"
}

/// Alias for template detection (name residual).
#[cfg(test)]
pub fn is_oil_derrick_structure(name: &str) -> bool {
    is_oil_derrick_template(name)
}

/// Whether residual Oil Derrick can award periodic cash this frame.
///
/// Matches C++ AutoDepositUpdate::update plus GameLogic.cpp:3715-3718:
/// alive, construction complete, not neutral-controlled, not disabled.
/// Disabled objects keep their deposit schedule (module not called).
pub fn is_legal_oil_derrick_income_source(
    is_alive: bool,
    is_constructed: bool,
    is_neutral: bool,
    is_disabled: bool,
) -> bool {
    is_alive && is_constructed && !is_neutral && !is_disabled
}

/// C++ AutoDepositUpdate::getUpgradedSupplyBoost residual for oil derrick.
///
/// Retail: UpgradedBoost UpgradeType:Upgrade_AmericaSupplyLines Boost:20.
#[cfg(test)]
pub fn oil_derrick_deposit_amount(has_supply_lines: bool) -> (u32, u32) {
    let boost = if has_supply_lines {
        OIL_DERRICK_SUPPLY_LINES_BOOST
    } else {
        0
    };
    (OIL_DERRICK_DEPOSIT_AMOUNT.saturating_add(boost), boost)
}

/// C++ AutoDepositUpdate / HackInternetAIUpdate floating-text local display gate.
///
/// When the source is STEALTHED, only the local controlling player (or a DETECTED
/// unit) may see the floating cash text. Cash still deposits either way.
///
/// ```text
/// if STEALTHED && !isLocallyControlled && !DETECTED → displayMoney = FALSE
/// ```
pub fn should_display_stealthed_floating_cash(
    is_stealthed: bool,
    is_detected: bool,
    is_locally_controlled: bool,
) -> bool {
    !(is_stealthed && !is_locally_controlled && !is_detected)
}

/// Host residual AutoDeposit floating cash text presentation.
///
/// C++ AutoDepositUpdate::update → InGameUI::addFloatingText(GUI:AddCash, pos+Z10,
/// playerColor | A230).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostAutoDepositFloatingText {
    pub text: String,
    pub text_key: String,
    pub position: Vec3,
    pub color_rgba: (u8, u8, u8, u8),
    pub amount: u32,
    pub spawn_frame: u32,
    pub source_id: ObjectId,
    /// True when this text was from InitialCaptureBonus residual.
    pub is_capture_bonus: bool,
}

/// Borrow the history in place so both registries keep their saved field layout.
pub(crate) struct DepositDisplay<'a> {
    pub(crate) rows: &'a mut Vec<HostAutoDepositFloatingText>,
    pub(crate) total: &'a mut u32,
    pub(crate) suppressed: &'a mut u32,
    pub(crate) scattered: &'a mut u32,
}

impl DepositDisplay<'_> {
    pub(crate) fn periodic(self, text: Option<HostAutoDepositFloatingText>, scattered: bool) {
        if scattered {
            *self.scattered = self.scattered.saturating_add(1);
        }
        if let Some(text) = text {
            self.push(text);
        } else {
            *self.suppressed = self.suppressed.saturating_add(1);
        }
    }

    pub(crate) fn push(self, text: HostAutoDepositFloatingText) {
        *self.total = self.total.saturating_add(1);
        self.rows.push(text);
        self.rows.drain(..self.rows.len().saturating_sub(32));
    }
}

impl HostAutoDepositFloatingText {
    pub fn new(
        source_id: ObjectId,
        position: Vec3,
        amount: u32,
        player_color_rgb: (u8, u8, u8),
        spawn_frame: u32,
        is_capture_bonus: bool,
    ) -> Self {
        Self {
            text: format!("+${amount}"),
            text_key: OIL_DERRICK_FLOATING_TEXT_ADD_CASH_KEY.to_string(),
            position: Vec3::new(
                position.x,
                position.y + OIL_DERRICK_FLOATING_TEXT_Z_OFFSET,
                position.z,
            ),
            color_rgba: (
                player_color_rgb.0,
                player_color_rgb.1,
                player_color_rgb.2,
                OIL_DERRICK_FLOATING_TEXT_ALPHA,
            ),
            amount,
            spawn_frame,
            source_id,
            is_capture_bonus,
        }
    }
}

/// Host residual honesty + per-derrick deposit schedule + capture bonus tracking.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HostOilDerrickRegistry {
    /// Number of successful residual periodic deposits.
    pub deposits: u32,
    /// Total cash from periodic AutoDeposit (includes SupplyLines boost).
    pub cash_total: u32,
    /// SupplyLines UpgradedBoost cash portion observed.
    pub supply_lines_boost_cash_total: u32,
    /// Number of residual capture bonuses awarded.
    pub capture_bonuses: u32,
    /// Total cash from InitialCaptureBonus.
    pub capture_bonus_cash_total: u32,
    /// Floating cash text residual descriptors spawned this session.
    pub floating_texts: Vec<HostAutoDepositFloatingText>,
    /// Floating cash text residual spawn count (honesty).
    pub floating_texts_total: u32,
    /// Floating cash text suppressed by STEALTHED local display gate.
    pub floating_texts_suppressed: u32,
    /// Structure geometry scatter residual applications (honesty).
    pub geometry_scatter_applications: u32,
    /// Next absolute logic frame each derrick may deposit.
    next_deposit_frame: BTreeMap<ObjectId, u32>,
    // Capture state belongs to every AutoDepositUpdate. Keep these fields
    // in their historical save positions, including when a non-tech building
    // authors InitialCaptureBonus. Only the periodic clocks are separate.
    /// Objects that have already received InitialCaptureBonus this lifetime.
    capture_bonus_awarded: BTreeSet<ObjectId>,
    /// Last non-neutral owner player id. C++ becomingTeamMember / awardInitialCaptureBonus
    /// always re-arms depositOnFrame on recapture even when the $1000 bonus is spent.
    last_non_neutral_owner: BTreeMap<ObjectId, u32>,
    // C++ m_initialized && m_awardInitialCaptureBonus. An early capture
    // resets the timer without ever entering this set. Older saves have
    // only the spent set, which remains authoritative.
    #[serde(default)]
    capture_bonus_armed: BTreeSet<ObjectId>,
}

impl HostOilDerrickRegistry {
    pub(crate) fn validate_save_state(
        &self,
        markets: &super::host_black_market::HostBlackMarketRegistry,
    ) -> Result<(), &'static str> {
        if self
            .floating_texts
            .iter()
            .any(|text| text.source_id.0 == 0 || !text.position.is_finite())
        {
            return Err("invalid floating-text row");
        }
        if self.next_deposit_frame.contains_key(&ObjectId(0))
            || self.last_non_neutral_owner.contains_key(&ObjectId(0))
            || self.capture_bonus_awarded.contains(&ObjectId(0))
        {
            return Err("invalid oil-derrick object id");
        }
        if self.capture_bonus_armed.iter().any(|id| {
            (!self.next_deposit_frame.contains_key(id) && markets.peek_next_deposit(*id).is_none())
                || self.capture_bonus_awarded.contains(id)
        }) {
            return Err("invalid oil-derrick capture eligibility");
        }
        Ok(())
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn deposits(&self) -> u32 {
        self.deposits
    }

    pub fn cash_total(&self) -> u32 {
        self.cash_total
    }

    pub fn capture_bonuses(&self) -> u32 {
        self.capture_bonuses
    }

    pub fn capture_bonus_cash_total(&self) -> u32 {
        self.capture_bonus_cash_total
    }

    pub fn supply_lines_boost_cash_total(&self) -> u32 {
        self.supply_lines_boost_cash_total
    }

    pub fn floating_texts_total(&self) -> u32 {
        self.floating_texts_total
    }

    /// Combined residual cash (periodic + capture bonus).
    pub fn total_cash_awarded(&self) -> u32 {
        self.cash_total
            .saturating_add(self.capture_bonus_cash_total)
    }

    /// Ensure derrick is tracked; returns the next deposit frame.
    /// Matches C++ AutoDepositUpdate ctor: depositOnFrame = now + depositFrame.
    pub fn ensure_scheduled(
        &mut self,
        derrick_id: ObjectId,
        current_frame: u32,
        deposit_interval_frames: u32,
    ) -> u32 {
        *self
            .next_deposit_frame
            .entry(derrick_id)
            .or_insert_with(|| current_frame.saturating_add(deposit_interval_frames))
    }
    /// Peek scheduled next deposit frame without inserting.
    pub fn peek_next_deposit(&self, derrick_id: ObjectId) -> Option<u32> {
        self.next_deposit_frame.get(&derrick_id).copied()
    }

    /// Force-set next deposit frame (GW writeback residual).
    pub fn set_next_deposit(&mut self, derrick_id: ObjectId, frame: u32) {
        self.next_deposit_frame.insert(derrick_id, frame);
    }

    /// When due, schedule next interval and record a deposit of `amount`.
    /// Returns deposited amount (0 if not yet due).
    ///
    /// `supply_lines_boost` is the UpgradedBoost portion included in `amount`
    /// (honesty tracking only; amount is already base+boost).
    pub fn try_deposit(
        &mut self,
        derrick_id: ObjectId,
        current_frame: u32,
        deposit_interval_frames: u32,
        amount: u32,
        supply_lines_boost: u32,
    ) -> u32 {
        let next = self.ensure_scheduled(derrick_id, current_frame, deposit_interval_frames);
        if current_frame < next {
            return 0;
        }
        // AutoDepositUpdate.cpp:126-141 initializes even a neutral or
        // unfinished structure before testing whether it can pay income.
        self.arm_capture_bonus(derrick_id);
        self.next_deposit_frame.insert(
            derrick_id,
            current_frame.saturating_add(deposit_interval_frames),
        );
        if amount == 0 {
            return 0;
        }
        self.deposits = self.deposits.saturating_add(1);
        self.cash_total = self.cash_total.saturating_add(amount);
        self.supply_lines_boost_cash_total = self
            .supply_lines_boost_cash_total
            .saturating_add(supply_lines_boost.min(amount));
        amount
    }

    pub(crate) fn retain_sources(&mut self, valid: impl Fn(&ObjectId) -> bool) {
        let stale: Vec<_> = self
            .next_deposit_frame
            .keys()
            .filter(|id| !valid(id))
            .copied()
            .collect();
        for id in stale {
            self.forget(id);
        }
    }

    pub fn record_floating_text(&mut self, text: HostAutoDepositFloatingText) {
        self.display().push(text);
    }

    pub(crate) fn display(&mut self) -> DepositDisplay<'_> {
        DepositDisplay {
            rows: &mut self.floating_texts,
            total: &mut self.floating_texts_total,
            suppressed: &mut self.floating_texts_suppressed,
            scattered: &mut self.geometry_scatter_applications,
        }
    }

    /// Award InitialCaptureBonus on the first eligible non-neutral gain.
    /// Returns bonus amount awarded (0 if already awarded / not eligible).
    ///
    /// Residual of Player::gainObject → AutoDepositUpdate::awardInitialCaptureBonus.
    /// Cash bonus is once per derrick instance life; the 12s deposit clock is
    /// re-armed separately via `note_non_neutral_gain` (C++ always resets
    /// `m_depositOnFrame` before the bonus early-out).
    pub fn try_capture_bonus(&mut self, derrick_id: ObjectId, amount: u32) -> u32 {
        if !self.take_capture_bonus(derrick_id, amount) {
            return 0;
        }
        self.capture_bonuses = self.capture_bonuses.saturating_add(1);
        self.capture_bonus_cash_total = self.capture_bonus_cash_total.saturating_add(amount);
        amount
    }

    pub(crate) fn arm_capture_bonus(&mut self, id: ObjectId) {
        if !self.capture_bonus_awarded.contains(&id) {
            self.capture_bonus_armed.insert(id);
        }
    }

    pub(crate) fn take_capture_bonus(&mut self, id: ObjectId, amount: u32) -> bool {
        if amount == 0 || !self.capture_bonus_armed.remove(&id) {
            return false;
        }
        self.capture_bonus_awarded.insert(id)
    }

    /// Whether a non-neutral gain has already spent the bonus.
    pub fn has_capture_bonus_awarded(&self, derrick_id: ObjectId) -> bool {
        self.capture_bonus_awarded.contains(&derrick_id)
    }

    /// C++ `awardInitialCaptureBonus` is invoked on every non-neutral gain
    /// (`Player::becomingTeamMember(yes)`). Returns true when owner changed
    /// (including first capture and recapture); caller must reset `depositOnFrame`.
    pub fn note_non_neutral_gain(&mut self, derrick_id: ObjectId, owner_key: u32) -> bool {
        match self.last_non_neutral_owner.insert(derrick_id, owner_key) {
            None => true,
            Some(prev) => prev != owner_key,
        }
    }

    /// Neutral owner: next playable gain is a becomingTeamMember edge.
    pub fn mark_neutral_owner(&mut self, derrick_id: ObjectId) {
        self.last_non_neutral_owner.remove(&derrick_id);
    }

    /// Reset deposit schedule after capture (C++ awardInitialCaptureBonus line 98).
    pub fn reschedule_after_capture(
        &mut self,
        derrick_id: ObjectId,
        current_frame: u32,
        deposit_interval_frames: u32,
    ) {
        self.next_deposit_frame.insert(
            derrick_id,
            current_frame.saturating_add(deposit_interval_frames),
        );
    }

    /// Drop schedule when a derrick is destroyed / gone.
    pub fn forget(&mut self, derrick_id: ObjectId) {
        self.next_deposit_frame.remove(&derrick_id);
        self.capture_bonus_awarded.remove(&derrick_id);
        self.capture_bonus_armed.remove(&derrick_id);
        self.last_non_neutral_owner.remove(&derrick_id);
    }

    pub(in crate::game_logic) fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        if self.next_deposit_frame.is_empty() {
            return;
        }
        crc.write_ascii("MARKER:OilDerricks");
        crc.write_u32(self.next_deposit_frame.len() as u32);
        for (&id, &next) in &self.next_deposit_frame {
            crc.write_u32(id.0);
            crc.write_u32(next);
            crc.write_bool(self.capture_bonus_armed.contains(&id));
            crc.write_bool(self.capture_bonus_awarded.contains(&id));
            crc.write_u32(self.last_non_neutral_owner.get(&id).copied().unwrap_or(u32::MAX));
        }
    }

    pub(crate) fn has_scheduled_deposits(&self) -> bool {
        !self.next_deposit_frame.is_empty()
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_detects_oil_derrick() {
        assert!(is_oil_derrick_template("TechOilDerrick"));
        assert!(is_oil_derrick_template("OilDerrick"));
        assert!(is_oil_derrick_template("TestOilDerrick"));
        assert!(is_oil_derrick_structure("TechOilDerrick"));
        assert!(!is_oil_derrick_template("TechOilRefinery"));
        assert!(!is_oil_derrick_template("GLABlackMarket"));
        assert!(!is_oil_derrick_template("AmericaSupplyCenter"));
    }

    #[test]
    fn legal_income_source_matrix() {
        assert!(is_legal_oil_derrick_income_source(true, true, false, false));
        assert!(!is_legal_oil_derrick_income_source(
            false, true, false, false
        ));
        assert!(!is_legal_oil_derrick_income_source(
            true, false, false, false
        ));
        assert!(!is_legal_oil_derrick_income_source(true, true, true, false));
        assert!(!is_legal_oil_derrick_income_source(true, true, false, true));
    }

    #[test]
    fn deposit_interval_matches_retail() {
        assert_eq!(OIL_DERRICK_DEPOSIT_AMOUNT, 200);
        assert_eq!(OIL_DERRICK_DEPOSIT_TIMING_MS, 12000);
        assert_eq!(OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES, 360);
        assert_eq!(deposit_interval_frames_from_ms(12000), 360);
        // C++ INI::parseDurationUnsignedInt uses ceilf, not round.
        assert_eq!(deposit_interval_frames_from_ms(1), 1);
        assert_eq!(deposit_interval_frames_from_ms(34), 2);
        assert_eq!(deposit_interval_frames_from_ms(100), 3);
        assert_eq!(deposit_interval_frames_from_ms(101), 4);
        assert_eq!(OIL_DERRICK_INITIAL_CAPTURE_BONUS, 1000);

        let mut reg = HostOilDerrickRegistry::new();
        let id = ObjectId(1);
        assert_eq!(reg.try_deposit(id, 0, 360, OIL_DERRICK_DEPOSIT_AMOUNT, 0), 0);
        assert_eq!(reg.try_deposit(id, 360, 360, OIL_DERRICK_DEPOSIT_AMOUNT, 0), 200);
        assert_eq!(reg.try_deposit(id, 360, 360, OIL_DERRICK_DEPOSIT_AMOUNT, 0), 0);
        assert_eq!(reg.try_deposit(id, 720, 360, OIL_DERRICK_DEPOSIT_AMOUNT, 0), 200);
        assert_eq!(reg.deposits(), 2);
        assert_eq!(reg.cash_total(), 400);
    }

    #[test]
    fn supply_lines_boost_and_floating_text() {
        assert_eq!(oil_derrick_deposit_amount(false), (200, 0));
        assert_eq!(oil_derrick_deposit_amount(true), (220, 20));

        let mut reg = HostOilDerrickRegistry::new();
        let id = ObjectId(3);
        let (amount, boost) = oil_derrick_deposit_amount(true);
        // First observe schedules next deposit at frame 360.
        assert_eq!(reg.try_deposit(id, 0, 360, amount, boost), 0);
        assert_eq!(reg.try_deposit(id, 360, 360, amount, boost), 220);
        assert_eq!(reg.supply_lines_boost_cash_total(), 20);

        let ft = HostAutoDepositFloatingText::new(
            id,
            Vec3::new(10.0, 0.0, 20.0),
            220,
            (0, 128, 255),
            360,
            false,
        );
        assert_eq!(ft.text, "+$220");
        assert_eq!(ft.text_key, "GUI:AddCash");
        assert!((ft.position.y - 10.0).abs() < 0.01);
        assert_eq!(ft.color_rgba, (0, 128, 255, 230));
        reg.record_floating_text(ft);
        assert_eq!(reg.floating_texts_total(), 1);
    }

    #[test]
    fn capture_bonus_once_per_instance() {
        let mut reg = HostOilDerrickRegistry::new();
        let id = ObjectId(7);
        assert_eq!(reg.try_capture_bonus(id, OIL_DERRICK_INITIAL_CAPTURE_BONUS), 0);
        reg.ensure_scheduled(id, 0, 360);
        assert_eq!(reg.try_deposit(id, 359, 360, 0, 0), 0);
        assert_eq!(reg.try_capture_bonus(id, OIL_DERRICK_INITIAL_CAPTURE_BONUS), 0);
        assert_eq!(reg.try_deposit(id, 360, 360, 0, 0), 0);
        assert_eq!(
            reg.try_capture_bonus(id, OIL_DERRICK_INITIAL_CAPTURE_BONUS),
            1000
        );
        reg.try_deposit(id, 720, 360, 0, 0);
        assert_eq!(
            reg.try_capture_bonus(id, OIL_DERRICK_INITIAL_CAPTURE_BONUS),
            0,
            "capture bonus once only"
        );
        assert_eq!(reg.capture_bonuses(), 1);
        assert_eq!(reg.capture_bonus_cash_total(), 1000);
        assert_eq!(reg.total_cash_awarded(), 1000);
    }

    #[test]
    fn stealthed_local_display_gate() {
        // Visible when not stealthed.
        assert!(should_display_stealthed_floating_cash(false, false, false));
        assert!(should_display_stealthed_floating_cash(false, false, true));
        // Stealthed + local → show (local player sees own cash pings).
        assert!(should_display_stealthed_floating_cash(true, false, true));
        // Stealthed + detected (any viewer) → show.
        assert!(should_display_stealthed_floating_cash(true, true, false));
        // Stealthed + non-local + undetected → hide.
        assert!(!should_display_stealthed_floating_cash(true, false, false));

        let mut reg = HostOilDerrickRegistry::new();
        reg.display().periodic(None, false);
        assert_eq!(reg.floating_texts_suppressed, 1);
    }

    #[test]
    fn structure_geometry_scatter() {
        assert!((OIL_DERRICK_FLOATING_TEXT_SCATTER_SCALE - 0.3).abs() < 0.001);
        let (dx, dz) = structure_floating_text_scatter(0, 50.0, 40.0);
        // ±0.3 * major/minor → within ±15 / ±12 (integer GameClientRandomValue residual).
        assert!(dx.abs() <= 15.0 + 0.001);
        assert!(dz.abs() <= 12.0 + 0.001);
        for seed in 1..32u32 {
            let (x, z) = structure_floating_text_scatter(seed, 50.0, 40.0);
            assert!(x.abs() <= 15.0 + 0.001 && z.abs() <= 12.0 + 0.001, "seed {seed}: {x},{z}");
        }
        let zero = structure_floating_text_scatter(1, 0.0, 0.0);
        assert_eq!(zero, (0.0, 0.0));
        // Deterministic for same seed (pure ADC residual).
        let a = structure_floating_text_scatter(7, 25.0, 25.0);
        let b = structure_floating_text_scatter(7, 25.0, 25.0);
        assert_eq!(a, b);

        let mut reg = HostOilDerrickRegistry::new();
        let id = ObjectId(9);
        let (sx, sz) = structure_floating_text_scatter(
            9,
            OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS,
            OIL_DERRICK_DEFAULT_STRUCTURE_RADIUS,
        );
        let base = Vec3::new(100.0, 0.0, 200.0);
        let ft = HostAutoDepositFloatingText::new(
            id,
            Vec3::new(base.x + sx, base.y, base.z + sz),
            200,
            (255, 0, 0),
            360,
            false,
        );
        // Floating text Y still lifts by Z offset.
        assert!((ft.position.y - OIL_DERRICK_FLOATING_TEXT_Z_OFFSET).abs() < 0.01);
        assert!((ft.position.x - (100.0 + sx)).abs() < 0.01);
        assert!((ft.position.z - (200.0 + sz)).abs() < 0.01);
        reg.display().periodic(Some(ft), true);
        assert_eq!(reg.geometry_scatter_applications, 1);
        assert_eq!(reg.floating_texts_total(), 1);
    }

    #[test]
    fn oil_derrick_timing_constants_match_retail() {
        assert_eq!(oil_derrick_ms_to_frames(12_000), 360);
        assert_eq!(oil_derrick_ms_to_frames(2000), 60);
        assert_eq!(oil_derrick_ms_to_frames(5000), 150);
        assert_eq!(oil_derrick_ms_to_frames(500), 15);
    }
}
