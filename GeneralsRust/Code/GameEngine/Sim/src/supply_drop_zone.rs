//! Host America Supply Drop Zone residual cash + cargo DeliverPayload schedule.
//!
//! Residual slice (playability):
//! - Constructed `AmericaSupplyDropZone` / `*SupplyDropZone*` buildings schedule
//!   cargo DeliverPayload missions on a fixed interval matching retail
//!   FactionBuilding.ini OCLUpdate delays.
//! - MinDelay/MaxDelay residual **120000 ms → 3600 frames** at 30 FPS logic.
//! - OCL_AmericaSupplyDropZoneCrateDrop residual: **6 × SupplyDropZoneCrate**
//!   at MoneyProvided **250** each → base drop cash **$1500**.
//! - Optional SupplyLines residual: +25 per crate (**$1650** total) when the
//!   controlling player has Upgrade_AmericaSupplyLines.
//! - Host path (via `host_deliver_payload`): when OCL interval is due, queue a
//!   cargo-plane residual flight; after approach delay, spawn crate payloads at
//!   the zone and credit BuildingPickup residual cash (not full aircraft flight).
//!
//! Wave 64 residual pack (retail FactionBuilding.ini / ObjectCreationList.ini):
//! - Body: MaxHealth **1000**, BuildCost **2500**, BuildTime **45**s → **1350**f,
//!   EnergyProduction **-4**, ShroudClearingRange **100**, Geometry BOX **27**/ **27**/ **9**
//! - OCLUpdate: OCL_AmericaSupplyDropZoneCrateDrop, Min/MaxDelay **120000**ms → **3600**f,
//!   CreateAtEdge **Yes**
//! - Drop cash residual: 6 × 250 (+25 SupplyLines) → **1500** / **1650**
//! - Prerequisites residual: AmericaStrategyCenter; KindOf FS_SUPPLY_DROPZONE
//!
//! Fail-closed honesty:
//! - Not full CreateAtEdge cargo-plane Object / DeliverPayloadAIUpdate flight path
//!   (DropDelay stagger + delayed spawn residual closed via host_deliver_payload)
//! - AmericaCrateParachute fall-physics residual via host_deliver_payload
//!   (OpenDist 12.5 / PreferredHeight 100; not full container Object)
//! - Not full ControlBar OCL timer UI / sabotage timer-reset path
//! - Under-construction / neutral / dead residual-skip (C++ OCLUpdate::shouldCreate)
//! - Disabled / underpowered freezes the OCL timer (C++ OCLUpdate.cpp:102-106)

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Logic frames per second (host fixed step).
pub const SUPPLY_DROP_ZONE_LOGIC_FPS: f32 = 30.0;

/// Retail AmericaSupplyDropZone OCLUpdate MinDelay/MaxDelay (ms).
pub const SUPPLY_DROP_ZONE_DELAY_MS: u32 = 120_000;

/// Retail delay → frames at 30 FPS (parseDurationUnsignedInt).
/// 120000 ms / (1000/30) = 3600 frames.
pub const SUPPLY_DROP_ZONE_INTERVAL_FRAMES: u32 = 3600;

/// Retail OCL_AmericaSupplyDropZoneCrateDrop Payload count.
pub const SUPPLY_DROP_ZONE_CRATE_COUNT: u32 = 6;

/// Retail SupplyDropZoneCrate MoneyCrateCollide MoneyProvided.
pub const SUPPLY_DROP_ZONE_MONEY_PER_CRATE: u32 = 250;

/// Retail SupplyDropZoneCrate UpgradedBoost for Upgrade_AmericaSupplyLines.
pub const SUPPLY_DROP_ZONE_SUPPLY_LINES_BOOST_PER_CRATE: u32 = 25;

/// Residual base cash per drop (6 × 250).
pub const SUPPLY_DROP_ZONE_DROP_CASH: u32 =
    SUPPLY_DROP_ZONE_CRATE_COUNT * SUPPLY_DROP_ZONE_MONEY_PER_CRATE;

/// Residual cash per drop with Supply Lines (6 × (250 + 25)).
pub const SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES: u32 = SUPPLY_DROP_ZONE_CRATE_COUNT
    * (SUPPLY_DROP_ZONE_MONEY_PER_CRATE + SUPPLY_DROP_ZONE_SUPPLY_LINES_BOOST_PER_CRATE);

/// Audio residual when supply drop zone credits cash (fail-closed host cue).
pub const SUPPLY_DROP_ZONE_DROP_AUDIO: &str = "SupplyDropZoneDrop";

/// Retail OCLUpdate OCL name residual.
pub const SUPPLY_DROP_ZONE_OCL: &str = "OCL_AmericaSupplyDropZoneCrateDrop";
/// Retail OCLUpdate CreateAtEdge residual.
pub const SUPPLY_DROP_ZONE_CREATE_AT_EDGE: bool = true;
/// Retail ActiveBody MaxHealth residual.
pub const SUPPLY_DROP_ZONE_MAX_HEALTH: f32 = 1000.0;
/// Retail BuildCost residual.
pub const SUPPLY_DROP_ZONE_BUILD_COST: u32 = 2500;
/// Retail BuildTime residual (seconds).
pub const SUPPLY_DROP_ZONE_BUILD_TIME_SEC: f32 = 45.0;
/// BuildTime 45s → 1350 frames @ 30 FPS.
pub const SUPPLY_DROP_ZONE_BUILD_TIME_FRAMES: u32 = 1350;
/// Retail EnergyProduction residual.
pub const SUPPLY_DROP_ZONE_ENERGY_PRODUCTION: i32 = -4;
/// Retail ShroudClearingRange residual.
pub const SUPPLY_DROP_ZONE_SHROUD_CLEARING_RANGE: f32 = 100.0;
/// Retail GeometryMajorRadius residual.
pub const SUPPLY_DROP_ZONE_GEOMETRY_MAJOR_RADIUS: f32 = 27.0;
/// Retail GeometryMinorRadius residual.
pub const SUPPLY_DROP_ZONE_GEOMETRY_MINOR_RADIUS: f32 = 27.0;
/// Retail GeometryHeight residual.
pub const SUPPLY_DROP_ZONE_GEOMETRY_HEIGHT: f32 = 9.0;
/// Retail Prerequisites residual.
pub const SUPPLY_DROP_ZONE_PREREQUISITE: &str = "AmericaStrategyCenter";
/// Retail KindOf FS_SUPPLY_DROPZONE residual token honesty.
pub const SUPPLY_DROP_ZONE_KIND_OF_FS_TOKEN: &str = "FS_SUPPLY_DROPZONE";
/// Retail UpgradeCameo residual for SupplyLines.
pub const SUPPLY_DROP_ZONE_SUPPLY_LINES_UPGRADE: &str = "Upgrade_AmericaSupplyLines";

/// Convert delay milliseconds to logic frames (30 FPS residual).
pub fn drop_interval_frames_from_ms(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / SUPPLY_DROP_ZONE_LOGIC_FPS)).round() as u32
}

/// Cash amount for one residual drop (base or Supply Lines boosted).
pub fn drop_cash_amount(has_supply_lines: bool) -> u32 {
    if has_supply_lines {
        SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES
    } else {
        SUPPLY_DROP_ZONE_DROP_CASH
    }
}

/// True when a template is a residual America Supply Drop Zone structure.
///
/// Fail-closed: does **not** match crate / cargo / parachute payload names
/// (`SupplyDropZoneCrate`, `TestSupplyDropZoneCrate`) — only the structure.
pub fn is_supply_drop_zone_template(name: &str) -> bool {
    // Every accepting branch needs "supply" (or is the test name, which has
    // it too); skip the lowercase allocation for the per-frame common case.
    if !name
        .as_bytes()
        .windows(6)
        .any(|w| w.eq_ignore_ascii_case(b"supply"))
    {
        return false;
    }
    let n = name.to_ascii_lowercase();
    // Exclude cargo payload / crate residuals (substring would false-positive).
    if n.contains("crate") || n.contains("cargo") || n.contains("parachute") {
        return false;
    }
    n.contains("supplydropzone")
        || n.contains("supply_drop_zone")
        || (n.contains("dropzone") && n.contains("supply"))
        || n == "testsupplydropzone"
}

/// Alias for template detection (name residual).
pub fn is_supply_drop_zone_structure(name: &str) -> bool {
    is_supply_drop_zone_template(name)
}

/// Whether residual Supply Drop Zone can award cash this frame.
///
/// Matches C++ OCLUpdate::shouldCreate / update gates (subset):
/// alive, construction complete, not neutral-controlled.
///
/// Disabled / underpowered is **not** an exclude here: C++
/// `OCLUpdate::update` still ticks and freezes `m_nextCreationFrame`.
pub fn is_legal_supply_drop_zone_income_source(
    is_alive: bool,
    is_constructed: bool,
    is_neutral: bool,
) -> bool {
    is_alive && is_constructed && !is_neutral
}

/// Host residual honesty + per-zone drop schedule.
#[derive(Debug, Clone, Default)]
pub struct HostSupplyDropZoneRegistry {
    /// Number of successful residual cash drops (BuildingPickup residual).
    pub drops: u32,
    /// Number of cargo flights started (OCL create residual).
    pub flights_started: u32,
    /// Total cash credited via residual supply drop zone path.
    pub cash_total: u32,
    /// Portion of cash_total from SupplyLines crate boost residual.
    pub supply_lines_boost_cash_total: u32,
    /// Next absolute logic frame each zone may start a cargo flight.
    next_drop_frame: HashMap<ObjectId, u32>,
}

impl HostSupplyDropZoneRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn drops(&self) -> u32 {
        self.drops
    }

    pub fn flights_started(&self) -> u32 {
        self.flights_started
    }

    pub fn cash_total(&self) -> u32 {
        self.cash_total
    }

    pub fn supply_lines_boost_cash_total(&self) -> u32 {
        self.supply_lines_boost_cash_total
    }

    /// Ensure zone is tracked; returns the next drop frame for this zone.
    ///
    /// Matches C++ OCLUpdate::update first-try path:
    /// `m_nextCreationFrame == 0` → setNextCreationFrame() without creating,
    /// so the first drop is after one full interval from first observation.
    pub fn ensure_scheduled(&mut self, zone_id: ObjectId, current_frame: u32) -> u32 {
        *self.next_drop_frame.entry(zone_id).or_insert_with(|| {
            current_frame.saturating_add(SUPPLY_DROP_ZONE_INTERVAL_FRAMES.max(1))
        })
    }

    /// Peek scheduled next drop frame without inserting.
    pub fn peek_next_drop(&self, zone_id: ObjectId) -> Option<u32> {
        self.next_drop_frame.get(&zone_id).copied()
    }

    /// Force-set next drop frame (save/load writeback residual).
    pub fn set_next_drop(&mut self, zone_id: ObjectId, frame: u32) {
        self.next_drop_frame.insert(zone_id, frame);
    }

    /// When OCL interval is due, schedule next interval and record a cargo flight
    /// start (CreateAtEdge residual). Returns true when a flight should queue.
    ///
    /// Cash is credited later via [`Self::record_payload_cash`] when the
    /// DeliverPayload residual completes (BuildingPickup residual).
    pub fn try_start_flight(&mut self, zone_id: ObjectId, current_frame: u32) -> bool {
        let next = self.ensure_scheduled(zone_id, current_frame);
        if current_frame < next {
            return false;
        }
        self.next_drop_frame.insert(
            zone_id,
            current_frame.saturating_add(SUPPLY_DROP_ZONE_INTERVAL_FRAMES.max(1)),
        );
        self.flights_started = self.flights_started.saturating_add(1);
        true
    }

    /// Record BuildingPickup residual cash after cargo payload lands.
    ///
    /// `supply_lines_boost` is the optional Upgrade_AmericaSupplyLines portion
    /// of `amount` (observability only; amount already includes it).
    pub fn record_payload_cash(&mut self, amount: u32, supply_lines_boost: u32) {
        if amount == 0 {
            return;
        }
        self.drops = self.drops.saturating_add(1);
        self.cash_total = self.cash_total.saturating_add(amount);
        self.supply_lines_boost_cash_total = self
            .supply_lines_boost_cash_total
            .saturating_add(supply_lines_boost.min(amount));
    }

    /// When due, schedule next interval and immediately record a drop of `amount`.
    ///
    /// Convenience for registry unit tests / legacy immediate-cash path.
    /// Live GameLogic prefers [`Self::try_start_flight`] + delayed
    /// [`Self::record_payload_cash`] via host_deliver_payload.
    ///
    /// Returns deposited amount (0 if not yet due).
    pub fn try_drop(
        &mut self,
        zone_id: ObjectId,
        current_frame: u32,
        amount: u32,
        supply_lines_boost: u32,
    ) -> u32 {
        if amount == 0 {
            return 0;
        }
        if !self.try_start_flight(zone_id, current_frame) {
            return 0;
        }
        self.record_payload_cash(amount, supply_lines_boost);
        amount
    }

    /// Drop schedule when a zone is destroyed / gone.
    pub fn forget(&mut self, zone_id: ObjectId) {
        self.next_drop_frame.remove(&zone_id);
    }

    /// C++ `OCLUpdate::resetTimer` → `setNextCreationFrame`
    /// (`OCLUpdate.cpp:199-225`). Retail min==max delay is 3600 frames.
    pub fn reset_timer(&mut self, zone_id: ObjectId, current_frame: u32) {
        self.next_drop_frame.insert(
            zone_id,
            current_frame.saturating_add(SUPPLY_DROP_ZONE_INTERVAL_FRAMES.max(1)),
        );
    }

    /// C++ `OCLUpdate::update` (`OCLUpdate.cpp:102-106`):
    /// `if (getObject()->isDisabled()) { m_nextCreationFrame++; return; }`
    ///
    /// Push the drop deadline forward one frame so remaining time is frozen
    /// for brownout (`DISABLED_UNDERPOWERED`), EMP, hack, and script disable.
    pub fn freeze_timer(&mut self, zone_id: ObjectId) {
        let next = self.next_drop_frame.entry(zone_id).or_insert(0);
        *next = next.saturating_add(1);
    }

    /// Snapshot of currently tracked zone object ids (for stale cleanup).
    pub fn next_drop_keys(&self) -> Vec<ObjectId> {
        self.next_drop_frame.keys().copied().collect()
    }

    /// Wave 1031: ControlBar OCL timer residual seconds for a zone object.
    ///
    /// `ceil(remaining_frames / LOGIC_FPS)` when next_drop_frame is tracked.
    pub fn remaining_ocl_timer_seconds(&self, zone_id: ObjectId, current_frame: u32) -> u32 {
        let Some(&next) = self.next_drop_frame.get(&zone_id) else {
            return 0;
        };
        let rem_frames = next.saturating_sub(current_frame);
        if rem_frames == 0 {
            return 0;
        }
        (rem_frames + (SUPPLY_DROP_ZONE_LOGIC_FPS as u32) - 1) / (SUPPLY_DROP_ZONE_LOGIC_FPS as u32)
    }
}

// --- Wave 64 residual honesty packs ---

impl HostSupplyDropZoneRegistry {
    pub fn snapshot(&self) -> SupplyDropZoneRegistrySnapshot {
        let mut next_drops: Vec<_> = self
            .next_drop_frame
            .iter()
            .map(
                |(&zone_id, &next_drop_frame)| SupplyDropZoneNextDropSnapshot {
                    zone_id,
                    next_drop_frame,
                },
            )
            .collect();
        next_drops.sort_unstable_by_key(|row| row.zone_id);
        SupplyDropZoneRegistrySnapshot {
            drops: self.drops,
            flights_started: self.flights_started,
            cash_total: self.cash_total,
            supply_lines_boost_cash_total: self.supply_lines_boost_cash_total,
            next_drops,
        }
    }

    pub fn from_snapshot(snapshot: &SupplyDropZoneRegistrySnapshot) -> Self {
        Self {
            drops: snapshot.drops,
            flights_started: snapshot.flights_started,
            cash_total: snapshot.cash_total,
            supply_lines_boost_cash_total: snapshot.supply_lines_boost_cash_total,
            next_drop_frame: snapshot
                .next_drops
                .iter()
                .map(|row| (row.zone_id, row.next_drop_frame))
                .collect(),
        }
    }
}

/// Supply-drop timer continuation with rows ordered by object ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SupplyDropZoneRegistrySnapshot {
    pub drops: u32,
    pub flights_started: u32,
    pub cash_total: u32,
    pub supply_lines_boost_cash_total: u32,
    pub next_drops: Vec<SupplyDropZoneNextDropSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplyDropZoneNextDropSnapshot {
    pub zone_id: ObjectId,
    pub next_drop_frame: u32,
}
