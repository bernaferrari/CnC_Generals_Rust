//! Host supply-truck / warehouse / center helpers.
//!
//! C++: `SupplyTruckAIUpdate`, `SupplyWarehouseDockUpdate`, `SupplyCenterDockUpdate`.

use crate::game_logic::{DockKind, ObjectId};
use generals_sim::docking::DYNAMIC_APPROACH_VECTOR_FLAG;
use glam::Vec3;

/// C++ AI_DOCK session states that own an approach reservation.
pub fn is_live_dock_ai_state(state: &crate::game_logic::AIState) -> bool {
    matches!(
        state,
        crate::game_logic::AIState::Gathering
            | crate::game_logic::AIState::ReturningResources
            | crate::game_logic::AIState::SeekingRepair
            | crate::game_logic::AIState::SeekingHealing
            | crate::game_logic::AIState::Docking
            | crate::game_logic::AIState::Docked
    )
}

/// Retail `NumberApproachPositions` for the live dock kinds the host owns.
/// Unknown / unauthored docks stay `0` (fail-closed: reserve refuses).
pub fn number_approach_positions_for_dock(
    template_name: &str,
    dock_kind: DockKind,
    is_repair_dock: bool,
    delete_when_empty: bool,
) -> i32 {
    // Rail docks use their parsed module data at both call sites.
    if dock_kind == DockKind::RailedTransport {
        return 0;
    }
    let name = template_name.to_ascii_lowercase();
    if is_repair_dock {
        return super::host_repair::REPAIR_DOCK_NUMBER_APPROACH_POSITIONS as i32;
    }
    if name.contains("supplypile") {
        return 5;
    }
    if name.contains("supplydock") {
        return DYNAMIC_APPROACH_VECTOR_FLAG;
    }
    match dock_kind {
        DockKind::SupplyWarehouse => {
            if delete_when_empty {
                5
            } else {
                9
            }
        }
        DockKind::SupplyCenter => {
            if name.contains("china") || name.contains("gla") {
                DYNAMIC_APPROACH_VECTOR_FLAG
            } else {
                9
            }
        }
        DockKind::RailedTransport => unreachable!("rail approach count is typed module data"),
        DockKind::None => 0,
    }
}

/// C++ `PATHFIND_CELL_SIZE_F` (`AIPathfind.h:416`).
pub const PATHFIND_CELL_SIZE_F: f32 = 10.0;
/// C++ twitch range: `0.4 * PATHFIND_CELL_SIZE_F`.
pub const WAREHOUSE_TWITCH_RANGE: f32 = 0.4 * PATHFIND_CELL_SIZE_F;
/// C++ `REGROUP_SUCCESS_DISTANCE_SQUARED` (`SupplyTruckAIUpdate.cpp:42`).
pub const REGROUP_SUCCESS_DISTANCE_SQUARED: f32 = 225.0;
/// C++ `FindPositionOptions.maxRadius` for regroup (`SupplyTruckAIUpdate.cpp:588`).
pub const REGROUP_FIND_POSITION_RADIUS: f32 = 100.0;
/// C++ `GUI:AddCash` key (`SupplyCenterDockUpdate.cpp:129`).
pub const SUPPLY_CENTER_ADD_CASH_KEY: &str = "GUI:AddCash";
/// C++ `GameMakeColor(0,0,0,230)` OR'd onto player color.
pub const SUPPLY_CENTER_FLOATING_TEXT_ALPHA: u8 = 230;

/// C++ `SupplyTruckAIUpdate::getWarehouseScanDistance` — AI players get 2×.
pub fn warehouse_scan_distance(authored: f32, is_computer: bool) -> f32 {
    if authored <= 0.0 {
        return 0.0;
    }
    if is_computer {
        authored * 2.0
    } else {
        authored
    }
}

/// C++ `SupplyWarehouseDockUpdate::action` close-enough
/// (`SupplyWarehouseDockUpdate.cpp:74-86`):
/// `curDistSqr = FROM_BOUNDINGSPHERE_2D` vs `sqr(docker_r*2)`.
/// `distCalcProc_BoundaryAndBoundary_2D` is the surface gap
/// `max(0, centerDist - r_docker - r_warehouse)`.
pub fn warehouse_too_far_2d(
    docker_xz: (f32, f32),
    warehouse_xz: (f32, f32),
    docker_bounding_circle_radius: f32,
    warehouse_bounding_circle_radius: f32,
) -> bool {
    let close = docker_bounding_circle_radius * 2.0;
    let dx = docker_xz.0 - warehouse_xz.0;
    let dz = docker_xz.1 - warehouse_xz.1;
    let center = (dx * dx + dz * dz).sqrt();
    let gap = (center
        - docker_bounding_circle_radius.max(0.0)
        - warehouse_bounding_circle_radius.max(0.0))
    .max(0.0);
    gap * gap > close * close
}

/// Host geometry circle: authored `GeometryInfo` when present, else mesh radius.
pub fn host_bounding_circle_radius(
    geometry_info_authored: bool,
    geometry_info_circle: f32,
    fallback_radius: f32,
) -> f32 {
    if geometry_info_authored {
        geometry_info_circle.max(0.0)
    } else {
        fallback_radius.max(0.0)
    }
}

/// C++ `gainOneBox` depleted-voice: play when no next warehouse, or next is
/// farther than `getWarehouseScanDistance()/4` (AI scan already 2×).
pub fn should_play_supplies_depleted_voice(
    next_warehouse_distance: Option<f32>,
    scan_distance: f32,
    voice: &str,
) -> bool {
    if voice.is_empty() {
        return false;
    }
    match next_warehouse_distance {
        None => true,
        Some(dist) => dist > scan_distance / 4.0,
    }
}

/// C++ `TheGameText->fetch("GUI:AddCash")` — retail English CSF is `$%d`.
pub fn format_gui_add_cash(value: u32) -> String {
    format!("${value}")
}

/// C++ hide popup only when the *center* is STEALTHED, not locally controlled,
/// and not DETECTED.
pub fn hide_stealth_supply_cash(
    center_stealthed: bool,
    center_locally_controlled: bool,
    center_detected: bool,
) -> bool {
    center_stealthed && !center_locally_controlled && !center_detected
}

/// C++ `setDockCrippled(true)` victim action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockCrippleVictimAction {
    None,
    KillGround,
    IdleAndForceWanting,
}

pub fn dock_cripple_victim_action(
    crippled: bool,
    docker_inside: bool,
    docker_airborne: bool,
) -> DockCrippleVictimAction {
    if !crippled {
        return DockCrippleVictimAction::None;
    }
    if docker_inside {
        if docker_airborne {
            DockCrippleVictimAction::None
        } else {
            DockCrippleVictimAction::KillGround
        }
    } else {
        DockCrippleVictimAction::IdleAndForceWanting
    }
}

/// C++ `UnitCrateCollide` `findPositionAround` maxRadius 20.
pub const UNIT_CRATE_FIND_POSITION_RADIUS: f32 = 20.0;

/// Ring search around `origin` (host Y-up) so spawned units do not stack.
pub fn find_position_around_xz(
    origin: Vec3,
    occupied: &[(Vec3, f32)],
    index: u32,
    seed: u32,
) -> Vec3 {
    let start_ang = (seed.wrapping_add(index.wrapping_mul(17)) as f32) * 0.37;
    let mut best = origin;
    for ring in 0..6u32 {
        let radius = (ring as f32) * (UNIT_CRATE_FIND_POSITION_RADIUS / 5.0);
        let steps = if ring == 0 { 1 } else { 8 };
        for step in 0..steps {
            let ang = start_ang + (step as f32) * (std::f32::consts::TAU / steps as f32);
            let candidate = Vec3::new(
                origin.x + ang.cos() * radius,
                origin.y,
                origin.z + ang.sin() * radius,
            );
            let blocked = occupied.iter().any(|(pos, r)| {
                let dx = pos.x - candidate.x;
                let dz = pos.z - candidate.z;
                dx * dx + dz * dz < (*r + 2.0) * (*r + 2.0)
            });
            if !blocked {
                return candidate;
            }
            best = candidate;
        }
    }
    best
}

/// C++ `Player::hasScience` residual — case-insensitive name match.
pub fn player_has_science<'a, I>(unlocked: I, required: &str) -> bool
where
    I: IntoIterator<Item = &'a str>,
{
    if required.is_empty() {
        return true;
    }
    let req = required.to_ascii_lowercase().replace('-', "_");
    unlocked.into_iter().any(|s| {
        let u = s.to_ascii_lowercase().replace('-', "_");
        u == req || u.ends_with(&req) || req.ends_with(&u)
    })
}

/// C++ KindOf mask test: every set bit in `mask` must be present on the killer.
pub fn killer_matches_kindof_mask(killer_kindof_names: &[&str], mask: u64) -> bool {
    if mask == 0 {
        return true;
    }
    let names = game_engine::common::system::kind_of::KIND_OF_BIT_NAMES;
    for (index, name) in names.iter().enumerate() {
        if index >= 64 {
            break;
        }
        if (mask & (1u64 << index)) == 0 {
            continue;
        }
        let want = name.to_ascii_uppercase();
        if !killer_kindof_names
            .iter()
            .any(|have| have.eq_ignore_ascii_case(&want))
        {
            return false;
        }
    }
    true
}

/// C++ `W3DModelDraw::updateDrawModuleSupplyStatus` (`W3DModelDraw.cpp:3907-3917`):
/// CARRYING when `currentSupply > 0`. Presentation stamps the mesh bit.
pub fn collector_carrying_from_boxes(current_boxes: i32) -> bool {
    current_boxes > 0
}

/// C++ `SupplyTruckWantsToPickUpOrDeliverBoxesState::update`
/// (`SupplyTruckAIUpdate.cpp:507-529`): `numBoxes > 0` docks a center
/// first. Empty cargo seeks a warehouse. Neither search falls through —
/// leftover `truck_states.rs` returns Failure → regroup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WantingDockTarget {
    Center,
    Warehouse,
}

/// Leftover `SupplyTruckWantsToPickUpOrDeliverBoxesState::update`
/// (`truck_states.rs:231-257`) — wire this instead of retargeting a
/// warehouse while the collector is still carrying.
pub fn wanting_dock_target(number_boxes: i32) -> WantingDockTarget {
    if number_boxes > 0 {
        WantingDockTarget::Center
    } else {
        WantingDockTarget::Warehouse
    }
}

/// SupplyWarehouseDockUpdate::setCashValue uses a float quotient and ceil.
fn warehouse_boxes_from_cash(cash: i32, value_per_box: i32) -> Option<i32> {
    let boxes = (cash as f32 / value_per_box as f32).ceil();
    if !(-2_147_483_648.0..2_147_483_648.0).contains(&boxes) {
        return None;
    }
    Some(boxes as i32)
}

/// Healing observations and clocks owned by one live game instance.
///
/// C++ `SupplyWarehouseCripplingBehavior::xfer` writes
/// `m_healingSupressedUntilFrame` + `m_nextHealingFrame`. `last_health` is the
/// live `onDamage` stand-in: first observation below max re-arms suppression.
/// Persist it so a mid-suppression load does not treat remaining damage as a
/// fresh hit and restart the full SelfHealSupression window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WarehouseCripplingState {
    pub last_health: f32,
    pub healing_suppressed_until_frame: u32,
    pub next_healing_frame: u32,
}

/// C++ `SupplyWarehouseCripplingBehavior::update` pulse after suppression.
pub fn warehouse_crippling_heal_amount(
    current_frame: u32,
    current_health: f32,
    max_health: f32,
    last_health: f32,
    healing_suppressed_until_frame: &mut u32,
    next_healing_frame: &mut u32,
) -> f32 {
    use crate::game_logic::host_structure_economy_residual::{
        SUPPLY_WAREHOUSE_SELF_HEAL_AMOUNT, SUPPLY_WAREHOUSE_SELF_HEAL_DELAY_FRAMES,
        SUPPLY_WAREHOUSE_SELF_HEAL_SUPPRESSION_FRAMES,
    };
    if current_health + 0.01 < last_health {
        *healing_suppressed_until_frame =
            current_frame.saturating_add(SUPPLY_WAREHOUSE_SELF_HEAL_SUPPRESSION_FRAMES);
        *next_healing_frame = *healing_suppressed_until_frame;
    }
    if max_health <= 0.0 || current_health >= max_health - f32::EPSILON {
        return 0.0;
    }
    if current_frame < *healing_suppressed_until_frame || current_frame < *next_healing_frame {
        return 0.0;
    }
    *next_healing_frame = current_frame.saturating_add(SUPPLY_WAREHOUSE_SELF_HEAL_DELAY_FRAMES);
    SUPPLY_WAREHOUSE_SELF_HEAL_AMOUNT
}

/// C++ `SupplyCenterDockUpdate::action` stealth grant gate:
/// center STEALTHED and (`isTemporaryGrant` or docker lacks `CAN_STEALTH`).
pub fn should_grant_temporary_stealth(
    center_stealthed: bool,
    grant_frames: u32,
    docker_is_temporary_grant: bool,
    docker_can_stealth: bool,
) -> bool {
    grant_frames > 0 && center_stealthed && (docker_is_temporary_grant || !docker_can_stealth)
}

/// C++ `DockUpdate::isClearToEnter`: only `m_activeDocker` may act.
/// Empty / dead active is reclaimable (update() promotes the next arriver).
pub fn dock_claim_active(
    current_active: Option<ObjectId>,
    current_active_alive: bool,
    claimant: ObjectId,
) -> Option<ObjectId> {
    match current_active {
        Some(id) if id == claimant => Some(id),
        Some(_) if current_active_alive => current_active,
        _ => Some(claimant),
    }
}

pub fn dock_is_clear_to_act(active: Option<ObjectId>, docker: ObjectId) -> bool {
    active == Some(docker)
}

/// C++ `SupplyWarehouseDockUpdate::action` (`SupplyWarehouseDockUpdate.cpp:89-111`)
/// tentatively `--m_boxesStored`, then `SupplyTruckAIUpdate::gainOneBox`
/// (`SupplyTruckAIUpdate.cpp:134-135`). Already at MaxBoxes fails and the
/// warehouse `++m_boxesStored` takes the box back. Fail-closed: no transfer.
pub fn warehouse_action_transfer_one_box(
    warehouse_boxes: i32,
    collector_boxes: i32,
    max_boxes: i32,
) -> (i32, i32, bool) {
    if warehouse_boxes == 0 {
        return (0, collector_boxes, false);
    }
    if collector_boxes >= max_boxes {
        return (warehouse_boxes, collector_boxes, false);
    }
    let Some(remaining) = warehouse_boxes.checked_sub(1) else {
        return (warehouse_boxes, collector_boxes, false);
    };
    (remaining, collector_boxes + 1, true)
}

/// Retail regular `AmericaVehicleChinook` `UpgradedSupplyBoost` (leftover INI parse = 4).
pub const REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST: u32 = 4;

/// C++ `ChinookAIUpdate` collectors: regular + Combat Chinook template names.
pub fn is_chinook_supply_collector(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    !n.is_empty() && n.contains("chinook")
}

/// C++ `ChinookAIUpdate::isAvailableForSupplying` (`ChinookAIUpdate.cpp:982-991`).
/// Non-Chinook collectors (trucks, workers) stay available.
pub fn chinook_available_for_supplying(
    is_chinook: bool,
    contain_count: usize,
    wanting_enter_or_exit: bool,
    is_overlord_style: bool,
) -> bool {
    if !is_chinook {
        return true;
    }
    !wanting_enter_or_exit && contain_count == 0 && !is_overlord_style
}

/// C++ `SupplyCenterDockUpdate::action` + `getUpgradedSupplyBoost`:
/// Chinooks return INI `UpgradedSupplyBoost` only with `Upgrade_AmericaSupplyLines`.
/// Trucks return 0. Worker shoes is a separate upgrade.
pub fn collector_supply_lines_boost(
    is_chinook: bool,
    is_combat_chinook: bool,
    authored_boost: u32,
    has_supply_lines: bool,
) -> u32 {
    if !is_chinook || !has_supply_lines {
        return 0;
    }
    if authored_boost > 0 {
        return authored_boost;
    }
    if is_combat_chinook {
        crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_UPGRADED_SUPPLY_BOOST
    } else {
        REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST
    }
}

impl crate::game_logic::GameLogic {
    /// Snapshot in stable ID order for the existing lifecycle-tail encoding.
    pub(crate) fn snapshot_warehouse_crippling_states(
        &self,
    ) -> Vec<(ObjectId, WarehouseCripplingState)> {
        let mut entries: Vec<_> = self
            .warehouse_crippling_states
            .iter()
            .map(|(id, state)| (*id, *state))
            .collect();
        entries.sort_by_key(|(id, _)| id.0);
        entries
    }

    /// Replace clocks only on the world being restored.
    pub(crate) fn restore_warehouse_crippling_states(
        &mut self,
        entries: Vec<(ObjectId, WarehouseCripplingState)>,
    ) {
        self.warehouse_crippling_states.clear();
        self.warehouse_crippling_states.extend(entries);
    }

    /// C++ `SupplyWarehouseCripplingBehavior` + `WAREHOUSE_SET_VALUE` drain.
    pub fn update_supply_warehouse_crippling(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_supply_warehouse_crippling_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_supply_warehouse_crippling_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.drain_warehouse_script_set_values_with_effects(effects);
        let frame = self.frame as u32;
        let objects = &self.objects;
        self.warehouse_crippling_states.retain(|id, _| {
            objects.get(id).is_some_and(|object| {
                object.is_alive()
                    && object.thing().template.dock_kind
                        == crate::game_logic::DockKind::SupplyWarehouse
            })
        });
        let warehouses: Vec<(ObjectId, std::sync::Weak<()>)> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && o.thing().template.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
            })
            .map(|(id, object)| {
                (
                    *id,
                    std::sync::Arc::downgrade(&object.visual_draw_identity_token),
                )
            })
            .collect();
        for (id, birth) in warehouses {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if !birth.ptr_eq(&std::sync::Arc::downgrade(&obj.visual_draw_identity_token)) {
                continue;
            }
            let max_h = obj.health.maximum.max(obj.max_health).max(1.0);
            let cur = obj.health.current;
            // C++ onDamage resets SelfHealSupression. First observation below
            // max means damage already happened (module would be awake).
            let amount = {
                let state =
                    self.warehouse_crippling_states
                        .entry(id)
                        .or_insert(WarehouseCripplingState {
                            last_health: if cur + 0.01 < max_h { max_h } else { cur },
                            healing_suppressed_until_frame: u32::MAX,
                            next_healing_frame: u32::MAX,
                        });
                let amount = warehouse_crippling_heal_amount(
                    frame,
                    cur,
                    max_h,
                    state.last_health,
                    &mut state.healing_suppressed_until_frame,
                    &mut state.next_healing_frame,
                );
                amount
            };
            // The module-state borrow ends before entering the receiving
            // world's synchronous Body/healing callbacks.
            if amount > 0.0 {
                // C++ SupplyWarehouseCripplingBehavior::update attemptHealing.
                // The source argument is NULL in the C++ call.
                self.apply_owned_healing_with_effects(id, amount, None, effects)?;
                // C++ resumes the module update after attemptHealing and reads
                // the body's post-callback health before deciding its cadence.
                let still_original = self.objects.get(&id).is_some_and(|obj| {
                    birth.ptr_eq(&std::sync::Arc::downgrade(&obj.visual_draw_identity_token))
                });
                if still_original {
                    if let Some(state) = self.warehouse_crippling_states.get_mut(&id) {
                        let obj = self.objects.get(&id).expect("validated warehouse birth");
                        state.last_health = obj.health.current;
                    }
                }
            } else if let Some(state) = self.warehouse_crippling_states.get_mut(&id) {
                state.last_health = cur;
            }
        }
        Ok(())
    }

    pub fn drain_warehouse_script_set_values(&mut self) {
        self.drain_warehouse_script_set_values_with_effects(&mut Default::default());
    }

    pub(crate) fn drain_warehouse_script_set_values_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        for (name, cash) in self.drain_warehouse_set_value_requests() {
            if let Some(id) = self.host_object_id_by_script_name(&name) {
                self.apply_warehouse_set_value_to_object_with_effects(id, cash, effects);
            }
        }
    }

    /// C++ `SupplyWarehouseDockUpdate::setCashValue`.
    pub fn apply_warehouse_set_value(&mut self, name: &str, cash: i32) -> bool {
        self.apply_warehouse_set_value_with_effects(name, cash, &mut Default::default())
    }

    pub(crate) fn apply_warehouse_set_value_with_effects(
        &mut self,
        name: &str,
        cash: i32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(id) = self.host_object_id_by_script_name(name) else {
            return false;
        };
        self.apply_warehouse_set_value_to_object_with_effects(id, cash, effects)
    }

    pub(crate) fn apply_warehouse_set_value_to_object_with_effects(
        &mut self,
        id: ObjectId,
        cash: i32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let value_per_box = self.supply_box_value();
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        if obj.thing().template.dock_kind != crate::game_logic::DockKind::SupplyWarehouse {
            return false;
        }
        let Some(boxes) = warehouse_boxes_from_cash(cash, value_per_box) else {
            return false;
        };
        obj.set_warehouse_boxes(boxes);
        let max = obj.get_template().dock_starting_boxes.unwrap_or(0);
        self.update_receiving_drawable_supply_status(id, max, boxes, effects);
        true
    }

    /// SupplyTruckAIUpdate.cpp:116–128 and WorkerAIUpdate.cpp:1029–1042.
    /// A deposit or transport diversion drains successful box losses in order.
    pub(crate) fn drain_receiving_supply_boxes(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        let Some(carrier) = self.objects.get_mut(&id) else {
            return 0;
        };
        let Some(metadata) = carrier.get_template().supply_truck_metadata else {
            return 0;
        };
        let carried = carrier.carried_supply_boxes();
        if carried <= 0 || effects.view.is_none() {
            // The detached/headless path observes only the final cargo. A
            // negative restored count retains the existing Main normalization.
            if carried != 0 {
                carrier.set_carried_supply_boxes(0);
            }
            return carried.max(0) as u32;
        }
        for remaining in (0..carried).rev() {
            self.objects
                .get_mut(&id)
                .expect("box callback cannot replace its host carrier")
                .set_carried_supply_boxes(remaining);
            self.update_receiving_drawable_supply_status(id, metadata.max_boxes, remaining, effects);
        }
        carried as u32
    }

    /// SupplyWarehouseDockUpdate.cpp:104/158 and SupplyTruckAIUpdate.cpp:125.
    /// The signed gameplay count is already installed before the Drawable call.
    pub(crate) fn update_receiving_drawable_supply_status(
        &mut self,
        id: ObjectId,
        max: i32,
        current: i32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.update_receiving_drawable_supply_status_inner(id, max, current, false, effects);
    }

    /// SupplyWarehouseDockUpdate.cpp:197–208. This is a visual postprocess
    /// of already restored signed stock on the current warehouse Drawable.
    #[cfg(feature = "game_client")]
    pub(crate) fn post_process_restored_supply_warehouses(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        if !self.native_drawable_birth_context().in_load_game {
            return Err("supply postprocess requires a saved snapshot admission".into());
        }
        for id in self.restored_supply_warehouse_ids() {
            let object = &self.objects[&id];
            let maximum = object.get_template().dock_starting_boxes.unwrap_or(0);
            let current = object.warehouse_boxes();
            self.update_receiving_drawable_supply_status_inner(id, maximum, current, true, effects);
        }
        Ok(())
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn restored_supply_warehouse_ids(&self) -> Vec<ObjectId> {
        self.objects.registered().filter_map(|(id, object)| {
            (object.get_template().dock_kind == crate::game_logic::DockKind::SupplyWarehouse)
                .then_some(*id)
        }).collect()
    }

    fn update_receiving_drawable_supply_status_inner(
        &mut self,
        id: ObjectId,
        max: i32,
        current: i32,
        restoring: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        #[cfg(not(feature = "game_client"))]
        let _ = (id, max, current, restoring, effects);
        #[cfg(feature = "game_client")]
        {
            let Some(view) = effects.view.as_deref_mut() else {
                return;
            };
            let Ok(mut source) = self.current_native_slave_source(
                id, self.local_player_id().unwrap_or_default(),
            ) else {
                return;
            };
            let Some(template) = self.templates.get(&source.template_name)
                .and_then(|template| template.receiving_client_template.as_ref())
            else {
                return;
            };
            if restoring {
                // The saved logical Drawable state precedes the module
                // callback and can differ from the Object's projected bits.
                let Ok(Some(bits)) = view.drawable_model_condition_bits(&source) else {
                    return;
                };
                source.condition_bits = bits;
            }
            let carry = 1u128 << crate::game_logic::host_enum_table_residual::carrying_model_bit();
            source.condition_bits = (source.condition_bits & !carry)
                | if current > 0 { carry } else { 0 };
            let accepted = view.update_drawable_supply_status(
                &source, template.receiving_supply_draw_modules(),
                &self.world_services.common().system.runtime_global_data, max, current,
            );
            if accepted
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.model_condition_bits =
                    (object.model_condition_bits & !carry) | (source.condition_bits & carry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warehouse_action_does_not_debit_when_collector_already_at_max_boxes() {
        // Last remaining box + full collector: C++ take-back, warehouse stays.
        assert_eq!(warehouse_action_transfer_one_box(1, 4, 4), (1, 4, false));
        assert_eq!(warehouse_action_transfer_one_box(10, 4, 4), (10, 4, false));
        // Room for one more: debit and credit.
        assert_eq!(warehouse_action_transfer_one_box(1, 3, 4), (0, 4, true));
        assert_eq!(warehouse_action_transfer_one_box(0, 2, 4), (0, 2, false));
        assert_eq!(warehouse_action_transfer_one_box(-1, 0, 4), (-2, 1, true));
        assert_eq!(warehouse_action_transfer_one_box(-1, 4, 4), (-1, 4, false));
        assert_eq!(warehouse_action_transfer_one_box(1, 0, -1), (1, 0, false));
    }

    #[test]
    fn temporary_stealth_grant_preserves_permanent_stealth() {
        assert!(should_grant_temporary_stealth(true, 600, false, false));
        assert!(!should_grant_temporary_stealth(true, 600, false, true));
        assert!(should_grant_temporary_stealth(true, 600, true, true));
        assert!(!should_grant_temporary_stealth(false, 600, false, false));
        assert!(!should_grant_temporary_stealth(true, 0, false, false));
    }

    #[test]
    fn single_active_docker_queue() {
        let a = ObjectId(1);
        let b = ObjectId(2);
        let first = dock_claim_active(None, false, a);
        assert_eq!(first, Some(a));
        assert!(dock_is_clear_to_act(first, a));
        assert!(!dock_is_clear_to_act(first, b));
        let blocked = dock_claim_active(Some(a), true, b);
        assert_eq!(blocked, Some(a));
        let after_dead = dock_claim_active(Some(a), false, b);
        assert_eq!(after_dead, Some(b));
    }

    #[test]
    fn loaded_chinook_is_not_available_for_supplying() {
        // C++ ChinookAIUpdate::isAvailableForSupplying (ChinookAIUpdate.cpp:982-991).
        assert!(is_chinook_supply_collector("AmericaVehicleChinook"));
        assert!(is_chinook_supply_collector("AirF_AmericaVehicleChinook"));
        assert!(!is_chinook_supply_collector("ChinaVehicleSupplyTruck"));
        assert!(chinook_available_for_supplying(true, 0, false, false));
        assert!(!chinook_available_for_supplying(true, 1, false, false));
        assert!(!chinook_available_for_supplying(true, 0, true, false));
        assert!(!chinook_available_for_supplying(true, 0, false, true));
        assert!(chinook_available_for_supplying(false, 3, true, true));
    }

    #[test]
    fn supply_lines_boost_is_chinook_ini_only() {
        // C++ ChinookAIUpdate::getUpgradedSupplyBoost (ChinookAIUpdate.cpp:1644-1652)
        // vs SupplyTruckAIUpdate.h:196 returning 0.
        assert_eq!(collector_supply_lines_boost(false, false, 0, true), 0);
        assert_eq!(collector_supply_lines_boost(true, false, 0, false), 0);
        assert_eq!(
            collector_supply_lines_boost(true, false, 0, true),
            REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST
        );
        assert_eq!(collector_supply_lines_boost(true, true, 0, true), 60);
        assert_eq!(collector_supply_lines_boost(true, true, 4, true), 4);
    }

    #[test]
    fn warehouse_close_enough_is_bounding_sphere_gap() {
        // Hull contact: center 35, r 10+20, gap 5 vs docker diameter 20.
        assert!(!warehouse_too_far_2d((0.0, 0.0), (35.0, 0.0), 10.0, 20.0));
        // Old center-to-center vs (r*2)^2 would reject this.
        assert!(35.0 * 35.0 > (10.0 * 2.0) * (10.0 * 2.0));
        assert!(warehouse_too_far_2d((0.0, 0.0), (60.0, 0.0), 10.0, 20.0));
        assert!(!warehouse_too_far_2d((0.0, 0.0), (5.0, 0.0), 10.0, 20.0));
    }

    #[test]
    fn gui_add_cash_is_retail_dollar_n() {
        assert_eq!(format_gui_add_cash(75), "$75");
        assert_eq!(format_gui_add_cash(0), "$0");
    }

    #[test]
    fn warehouse_set_value_ceils_boxes_from_cash() {
        assert_eq!(warehouse_boxes_from_cash(75, 75), Some(1));
        assert_eq!(warehouse_boxes_from_cash(76, 75), Some(2));
        assert_eq!(warehouse_boxes_from_cash(0, 75), Some(0));
        assert_eq!(warehouse_boxes_from_cash(-126, 125), Some(-1));
        assert_eq!(warehouse_boxes_from_cash(-1, 125), Some(0));
    }

    #[test]
    fn warehouse_crippling_heals_after_suppression() {
        let mut suppressed = 0;
        let mut next = 0;
        // Damage at frame 10 from 1000 → 200.
        let first =
            warehouse_crippling_heal_amount(10, 200.0, 1000.0, 1000.0, &mut suppressed, &mut next);
        assert_eq!(first, 0.0);
        assert_eq!(suppressed, 100);
        assert_eq!(next, 100);
        let mid =
            warehouse_crippling_heal_amount(99, 200.0, 1000.0, 200.0, &mut suppressed, &mut next);
        assert_eq!(mid, 0.0);
        let heal =
            warehouse_crippling_heal_amount(100, 200.0, 1000.0, 200.0, &mut suppressed, &mut next);
        assert!((heal - 5.0).abs() < 0.01);
        assert_eq!(next, 115);
        let full = warehouse_crippling_heal_amount(
            200,
            1000.0,
            1000.0,
            1000.0,
            &mut suppressed,
            &mut next,
        );
        assert_eq!(full, 0.0);
    }

    #[test]
    fn warehouse_self_heal_uses_receiving_body_callback_without_an_emitter() {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};

        fn world() -> (GameLogic, ObjectId) {
            let mut logic = GameLogic::new();
            let mut warehouse = ThingTemplate::new("OwnedWarehouse");
            warehouse
                .add_kind_of(KindOf::SupplySource)
                .add_kind_of(KindOf::Structure)
                .set_health(500.0);
            warehouse.dock_kind = crate::game_logic::DockKind::SupplyWarehouse;
            logic.templates.insert(warehouse.name.clone(), warehouse);
            let id = logic
                .create_object("OwnedWarehouse", Team::GLA, Vec3::ZERO)
                .unwrap();
            logic
                .host_object_mut(id)
                .unwrap()
                .internal_change_health(-300.0);
            (logic, id)
        }

        let (mut receiving, id) = world();
        let (peer, peer_id) = world();
        assert_eq!(id, peer_id);
        receiving.frame = 0;
        receiving.update_supply_warehouse_crippling().unwrap();
        receiving.frame = 90;
        receiving.update_supply_warehouse_crippling().unwrap();

        let healed = receiving.host_object(id).unwrap();
        assert!((healed.health.current - 205.0).abs() < 0.01);
        assert_eq!(healed.last_damage_info_type, Some(DamageType::Healing));
        assert_eq!(healed.last_damage_source, None);
        assert_eq!(healed.last_healing_timestamp, Some(90));
        let foreign = peer.host_object(peer_id).unwrap();
        assert_eq!(foreign.health.current, 200.0);
        assert_eq!(foreign.last_damage_info_type, None);
        assert_eq!(foreign.last_healing_timestamp, None);
    }

    #[test]
    fn warehouse_crippling_snapshot_keeps_mid_suppression_cadence() {
        let id = ObjectId(7);
        let mut source = crate::game_logic::GameLogic::new();
        source.restore_warehouse_crippling_states(vec![(
            id,
            WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 100,
                next_healing_frame: 100,
            },
        )]);
        let snap = source.snapshot_warehouse_crippling_states();
        let mut other = crate::game_logic::GameLogic::new();
        other.restore_warehouse_crippling_states(vec![(
            ObjectId(99),
            WarehouseCripplingState {
                last_health: 1.0,
                healing_suppressed_until_frame: 1,
                next_healing_frame: 1,
            },
        )]);
        source.restore_warehouse_crippling_states(snap);
        let states = source.snapshot_warehouse_crippling_states();
        assert_eq!(
            other.snapshot_warehouse_crippling_states()[0].0,
            ObjectId(99)
        );
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].0, id);
        let mut state = states[0].1;
        let mid = warehouse_crippling_heal_amount(
            50,
            200.0,
            1000.0,
            state.last_health,
            &mut state.healing_suppressed_until_frame,
            &mut state.next_healing_frame,
        );
        assert_eq!(mid, 0.0);
        assert_eq!(
            state.healing_suppressed_until_frame, 100,
            "mid-suppression load must not restart SelfHealSupression"
        );
        let heal = warehouse_crippling_heal_amount(
            100,
            200.0,
            1000.0,
            state.last_health,
            &mut state.healing_suppressed_until_frame,
            &mut state.next_healing_frame,
        );
        assert!((heal - 5.0).abs() < 0.01);
    }
}
