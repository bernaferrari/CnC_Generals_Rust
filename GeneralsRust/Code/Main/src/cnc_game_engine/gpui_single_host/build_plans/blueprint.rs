//! Portable GPUI construction plans. Only plain data crosses the clipboard.
//! Import does not issue commands, change selection or write to the profile.
use super::*;
use crate::game_logic::{GameLogic, ObjectId};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::io::{Read, Write};

const PREFIX: &str = "GEN1:";
const MAX_BYTES: usize = 65536;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Job {
    Unit(String),
    Upgrade(String),
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
}

fn validate(sites: &[Site]) -> bool {
    (1..=64).contains(&sites.len())
        && sites.iter().all(|s| {
            valid_name(&s.building.template)
                && s.building.facing.is_finite()
                && s.position.is_finite()
                && s.position.abs().max_element() <= 8192.
                && s.jobs.len() <= 16
                && s.jobs.iter().all(|j| match j {
                    Job::Unit(n) | Job::Upgrade(n) => valid_name(n),
                })
        })
}

fn encode(sites: &[Site]) -> Option<String> {
    let sites = relative_sites(sites);
    if !validate(&sites) {
        return None;
    }
    let json = serde_json::to_vec(&sites).ok()?;
    if json.len() > MAX_BYTES {
        return None;
    }
    let mut writer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    writer.write_all(&json).ok()?;
    let text = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(writer.finish().ok()?));
    (text.len() <= MAX_BYTES).then_some(text)
}

fn decode(text: &str) -> Option<Vec<Site>> {
    if text.len() > MAX_BYTES {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(text.trim().strip_prefix(PREFIX)?)
        .ok()?;
    let mut input = flate2::read::ZlibDecoder::new(bytes.as_slice());
    let mut data = Vec::new();
    input
        .by_ref()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > MAX_BYTES || input.total_in() != bytes.len() as u64 {
        return None;
    }
    let sites: Vec<Site> = serde_json::from_slice(&data).ok()?;
    validate(&sites).then_some(sites)
}

pub(super) fn copy_jobs(world: &GameLogic, id: ObjectId) -> Vec<Job> {
    world
        .host_object(id)
        .and_then(|o| o.building_data.as_ref())
        .into_iter()
        .flat_map(|b| b.production_queue.iter())
        .take(16)
        .map(|item| {
            if item.is_upgrade() {
                Job::Upgrade(item.template_name.clone())
            } else {
                Job::Unit(item.template_name.clone())
            }
        })
        .collect()
}

impl BuildPlans {
    pub(super) fn share(&self, engine: &mut CnCGameEngine, cx: &mut gpui::App) {
        let sites = if self.staged.is_empty() {
            self.layouts
                .get(self.current)
                .map(Vec::as_slice)
                .unwrap_or_default()
        } else {
            &self.staged
        };
        if let Some(code) = encode(sites) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code));
            engine.host_push_info_message("Blueprint copied · Paste with Ctrl or Cmd + V");
        } else {
            engine.host_push_info_message("Copy or stage a layout of up to 64 buildings first.");
        }
    }

    pub(in crate::cnc_game_engine::gpui_single_host) fn clipboard_key(
        &mut self,
        engine: &mut CnCGameEngine,
        key: &gpui::Keystroke,
        cx: &mut gpui::App,
    ) -> bool {
        let m = key.modifiers;
        if !(m.control || m.platform)
            || m.alt
            || m.shift
            || !matches!(key.key.as_str(), "c" | "v")
            || self.naming.is_some()
            || !available(engine)
            || engine.pending_structure_placement.is_some()
        {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        self.observe(
            engine.host_direct_visual_world_epoch,
            frame.local_player_id,
            frame.frame.0,
        );
        if key.key == "c" {
            if self.staged.is_empty() {
                if !frame.selected.iter().any(|&id| {
                    engine.presentation_ro(id).is_some_and(|o| {
                        frame.is_owned_by_local(o) && o.is_structure && !o.destroyed && !o.sold
                    })
                }) {
                    return false;
                }
                self.apply_at(engine, Action::Copy, None);
            }
            self.share(engine, cx);
            return true;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return false;
        };
        if !text.trim_start().starts_with(PREFIX) {
            return false;
        }
        self.import_code(engine, &text, None)
    }

    pub(in crate::cnc_game_engine::gpui_single_host) fn import_code(
        &mut self,
        engine: &mut CnCGameEngine,
        text: &str,
        anchor: Option<Vec3>,
    ) -> bool {
        if !available(engine) || engine.pending_structure_placement.is_some() {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        self.observe(
            engine.host_direct_visual_world_epoch,
            frame.local_player_id,
            frame.frame.0,
        );
        let Some(mut sites) = decode(text) else {
            engine.host_push_info_message("Invalid or oversized blueprint · Current plan kept");
            return true;
        };
        let total = sites.len();
        let world = &engine.game_logic;
        let mut buildable = std::collections::HashSet::new();
        for worker in &frame.objects {
            if !frame.is_owned_by_local(worker) || worker.destroyed || !worker.is_mobile {
                continue;
            }
            if let Some(commands) = world
                .host_object(worker.id)
                .and_then(|o| world.build_command_targets(o))
            {
                buildable.extend(
                    commands
                        .into_iter()
                        .filter(|(cmd, _)| cmd == "DOZER_CONSTRUCT")
                        .map(|(_, name)| name),
                );
            }
        }
        sites.retain(|s| {
            buildable.contains(&s.building.template)
                && !world.human_control_bar_buildable_hidden(&s.building.template)
        });
        if sites.is_empty() {
            engine.host_push_info_message(
                "No matching builder for this blueprint · Current plan kept",
            );
            return true;
        }
        let mut skipped = total - sites.len();
        for site in &mut sites {
            skipped += filter_jobs(world, site);
        }
        let count = sites.len();
        let anchor = anchor.map_or_else(
            || engine.placement_origin(None),
            |p| engine.align_build_point(p),
        );
        self.copy(sites);
        self.stage(anchor, |p| engine.sample_presentation_height_under(p));
        let label = if count == 1 { "site" } else { "sites" };
        let mut summary = format!("Preview · {count} {label}");
        if skipped > 0 {
            summary.push_str(&format!(" · {skipped} unavailable"));
        }
        engine.host_push_info_message(&summary);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blueprint_browser_air_base_respects_the_current_command_set() {
        let mut sites = decode(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/blueprints/air-base.txt"
        )))
        .unwrap();
        assert_eq!(sites.len(), 3);
        assert_eq!(sites[0].jobs, vec![Job::Unit("AmericaJetRaptor".into()); 2]);
        let mut world = GameLogic::new();
        let mut airport = crate::game_logic::ThingTemplate::new("AmericaAirfield");
        airport.command_set_name = "PlanAirfield".into();
        world
            .get_templates_mut()
            .insert("AmericaAirfield".into(), airport);
        world.load_own_command_ini_for_test("CommandButton PlanTrain\n Command = UNIT_BUILD\n Object = AmericaJetRaptor\nEnd\nCommandSet PlanAirfield\n 1 = PlanTrain\nEnd\n");
        sites[0].jobs.push(Job::Unit("Unavailable".into()));
        assert_eq!(filter_jobs(&world, &mut sites[0]), 1);
        assert_eq!(sites[0].jobs.len(), 2);
        world.set_control_bar_override("PlanAirfield", 0, None);
        assert_eq!(filter_jobs(&world, &mut sites[0]), 2);
    }

    #[test]
    fn blueprint_portable_roundtrip_and_limits() {
        let mut sites = super::super::tests::layout(50.);
        sites[0].jobs = vec![
            Job::Upgrade("Upgrade_One".into()),
            Job::Unit("Scout".into()),
        ];
        let encoded = encode(&sites).unwrap();
        assert_eq!(decode(&encoded).unwrap(), relative_sites(&sites));
        assert!(decode(&(encoded.clone() + "AA")).is_none());
        assert!(decode(&encoded.replace("GEN1", "GEN2")).is_none());
        assert!(decode("GEN1:garbage").is_none());
        assert!(encode(&vec![sites[0].clone(); 65]).is_none());
        sites[0].position.x = f32::NAN;
        assert!(encode(&sites).is_none());
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Schedule {
    factories: Vec<ProductionPlan>,
    waiting: Vec<(Site, u64)>,
    next_check: u64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ProductionPlan {
    site: Site,
    producer: Option<ObjectId>,
    missing_since: Option<u64>,
    deadline: u64,
}

// Foundations are created on admission, before the builder travels.
// A waiting Shift order has not reached the simulation yet.
fn missing_foundation(since: &mut Option<u64>, waiting: bool, now: u64) -> bool {
    if waiting {
        *since = None;
        return false;
    }
    now.saturating_sub(*since.get_or_insert(now)) >= 90
}

#[test]
fn blueprint_waits_for_dispatch_before_timing_out_missing_foundations() {
    let mut since = None;
    assert!(!missing_foundation(&mut since, false, 10));
    assert!(!missing_foundation(&mut since, true, 300));
    assert!(!missing_foundation(&mut since, false, 400));
    assert!(!missing_foundation(&mut since, false, 489));
    assert!(missing_foundation(&mut since, false, 490));
}

enum Decision {
    Wait,
    Skip,
    Train(String),
    Research(ObjectId, String),
}

fn command_buttons<'a>(
    world: &'a GameLogic,
    template: &str,
    override_set: Option<String>,
) -> impl Iterator<Item = game_engine::common::ini::ini_command_button::CommandButton> + 'a {
    override_set
        .filter(|s| !s.is_empty())
        .or_else(|| world.command_set_for_template(template))
        .and_then(|set| world.effective_command_slots(&set))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(move |slot| world.admitted_command_button(&slot))
}

fn filter_jobs(world: &GameLogic, site: &mut Site) -> usize {
    let before = site.jobs.len();
    if before == 0 {
        return 0;
    }
    let buttons: Vec<_> = command_buttons(world, &site.building.template, None).collect();
    site.jobs.retain(|job| {
        buttons.iter().any(|button| match job {
            Job::Unit(name) => {
                button.command == "UNIT_BUILD"
                    && button.object == *name
                    && !world.human_control_bar_buildable_hidden(name)
            }
            Job::Upgrade(name) => {
                matches!(button.command.as_str(), "PLAYER_UPGRADE" | "OBJECT_UPGRADE")
                    && button.upgrade == *name
            }
        })
    });
    before - site.jobs.len()
}

fn reserve(engine: &CnCGameEngine) -> u32 {
    engine.modern_setting("ModernPlanReserve", 0).max(0) as u32
}

fn within_budget(cash: u32, price: u32, keep: u32) -> bool {
    cash.checked_sub(price).is_some_and(|left| left >= keep)
}

fn shortfall(engine: &CnCGameEngine, name: &str) -> Option<u64> {
    let world = &engine.game_logic;
    let id = engine.current_player_id;
    let cash = world.get_player(id)?.resources.supplies;
    let template = world.get_templates().get(name)?;
    let price = world.modified_build_cost_supplies(id, name, template.build_cost.supplies);
    let keep = reserve(engine);
    (!within_budget(cash, price, keep))
        .then(|| u64::from(price) + u64::from(keep) - u64::from(cash))
}

#[test]
fn blueprint_cash_floor_allows_exact_change_and_rejects_overdraft() {
    assert!(within_budget(2000, 1500, 500));
    assert!(!within_budget(1999, 1500, 500));
    assert!(!within_budget(0, 1, 0));
    assert!(!within_budget(u32::MAX, u32::MAX, 1));
}

fn decide(engine: &CnCGameEngine, id: ObjectId, job: &Job) -> Decision {
    let world = &engine.game_logic;
    let Some(factory) = world.host_object(id) else {
        return Decision::Skip;
    };
    let Some(building) = factory.building_data.as_ref() else {
        return Decision::Skip;
    };
    if factory.is_disabled() || building.production_paused || !building.production_queue.is_empty()
    {
        return Decision::Wait;
    }
    let Some(player) = world.get_player(engine.current_player_id) else {
        return Decision::Skip;
    };
    let upgrade = match job {
        Job::Unit(name) => {
            if world.human_control_bar_buildable_hidden(name) {
                return Decision::Skip;
            }
            let Some(button) = command_buttons(
                world,
                &factory.template_name,
                factory.command_set_override.clone(),
            )
            .find(|b| b.command == "UNIT_BUILD" && &b.object == name) else {
                return Decision::Skip;
            };
            use crate::game_logic::host_production_buildable_command_residual::COMMAND_OPTION_NEED_UPGRADE;
            if button.options_bits & COMMAND_OPTION_NEED_UPGRADE == 0 {
                return if world.can_make_unit_ok(id, name) && shortfall(engine, name).is_none() {
                    Decision::Train(name.clone())
                } else {
                    Decision::Wait
                };
            }
            button.upgrade
        }
        Job::Upgrade(name) => name.clone(),
    };
    if upgrade.is_empty() {
        return Decision::Skip;
    }
    let local = world.is_object_scoped_upgrade(&upgrade);
    let complete = if local {
        factory.has_object_upgrade_complete(&upgrade)
    } else {
        player.has_unlocked_upgrade(&upgrade)
    };
    if complete {
        return match job {
            Job::Upgrade(_) => Decision::Skip,
            Job::Unit(name)
                if world.can_make_unit_ok(id, name) && shortfall(engine, name).is_none() =>
            {
                Decision::Train(name.clone())
            }
            _ => Decision::Wait,
        };
    }
    if !local && player.has_queued_upgrade(&upgrade) {
        return Decision::Wait;
    }
    let Some(frame) = engine.last_presentation_frame.as_ref() else {
        return Decision::Wait;
    };
    let mut eligible = false;
    for candidate in &frame.objects {
        if !candidate.is_structure
            || !frame.is_owned_by_local(candidate)
            || candidate.sold
            || candidate.destroyed
            || ((local || matches!(job, Job::Upgrade(_))) && candidate.id != id)
        {
            continue;
        }
        let Some(source) = world.host_object(candidate.id) else {
            continue;
        };
        if !command_buttons(
            world,
            &source.template_name,
            source.command_set_override.clone(),
        )
        .any(|b| {
            matches!(b.command.as_str(), "PLAYER_UPGRADE" | "OBJECT_UPGRADE")
                && b.upgrade == upgrade
        }) {
            continue;
        }
        if world.producer_refuses_completed_object_upgrade(candidate.id, &upgrade) {
            continue;
        }
        eligible = true;
        if candidate.under_construction
            || source.is_disabled()
            || !source
                .building_data
                .as_ref()
                .is_some_and(|b| !b.production_paused && b.production_queue.is_empty())
        {
            continue;
        }
        let cost = world
            .upgrade_template(&upgrade)
            .map(|u| u.get_cost().max(0) as u32)
            .unwrap_or_else(|| {
                crate::game_logic::host_upgrades::resolve_upgrade_retail_cost_supplies(&upgrade)
            });
        if !within_budget(player.resources.supplies, cost, reserve(engine)) {
            return Decision::Wait;
        }
        return Decision::Research(candidate.id, upgrade);
    }
    if eligible || matches!(job, Job::Unit(_)) {
        Decision::Wait
    } else {
        Decision::Skip
    }
}

impl Schedule {
    // A protected budget serializes dispatch so each purchase sees the
    // previous debit. Ordinary layouts retain immediate multi-builder issue.
    pub(super) fn wait_for_unlock(&mut self, engine: &CnCGameEngine, site: &Site) -> bool {
        let name = &site.building.template;
        let world = &engine.game_logic;
        if (reserve(engine) == 0
            && world.player_satisfies_build_prerequisites(engine.current_player_id, name))
            || world.human_control_bar_buildable_hidden(name)
            || self
                .waiting
                .iter()
                .any(|(s, _)| s.position.distance_squared(site.position) < 1.)
        {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        let (lo, hi) = engine.presentation_world_bounds();
        let nearby = frame.objects.iter().any(|o| {
            frame.is_owned_by_local(o)
                && !o.destroyed
                && !o.sold
                && o.is_mobile
                && crate::cnc_game_engine::quick_build::local_job_cost(
                    o.position,
                    site.position,
                    hi - lo,
                    0,
                )
                .is_some()
                && world.host_object(o.id).is_some_and(|unit| {
                    world.receiving_build_authorized(unit, name, "DOZER_CONSTRUCT") == Some(true)
                })
        });
        if !nearby {
            return false;
        }
        self.waiting
            .push((site.clone(), world.get_current_frame() + 30 * 600));
        true
    }

    pub(super) fn add(&mut self, site: &Site, now: u64) {
        if site.jobs.is_empty() {
            return;
        }
        self.factories.push(ProductionPlan {
            site: site.clone(),
            producer: None,
            missing_since: None,
            deadline: now + 30 * 600,
        });
    }

    pub(super) fn count(&self) -> usize {
        self.waiting.len()
            + self
                .factories
                .iter()
                .map(|p| p.site.jobs.len())
                .sum::<usize>()
    }
}

impl BuildPlans {
    pub(in crate::cnc_game_engine::gpui_single_host) fn run_schedule(
        &mut self,
        engine: &mut CnCGameEngine,
    ) {
        if self.schedule.factories.is_empty() && self.schedule.waiting.is_empty() {
            return;
        }
        let world = &engine.game_logic;
        let now = world.get_current_frame();
        let player = engine.current_player_id;
        if self.session != Some((engine.host_direct_visual_world_epoch, player))
            || now < self.last_tick as u64
            || !engine.modern_production_enabled()
            || engine.presentation_or_boot_in_replay_game()
        {
            self.schedule = Default::default();
            return;
        }
        if now < self.schedule.next_check
            || !world.command_queue.is_empty()
            || !engine.host_effective_input_enabled()
            || !available(engine)
        {
            return;
        }
        self.schedule.next_check = now + 10;
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return;
        };
        let waiting = &mut self.schedule.waiting;
        let before = waiting.len();
        waiting.retain(|(_, deadline)| *deadline >= now);
        if waiting.len() < before {
            engine.host_push_info_message("Blueprint expired · Unmet building requirements");
            return;
        }
        if !waiting.is_empty()
            && engine.pending_structure_placement.is_none()
            && !engine.is_dragging
            && !engine.modern_shift_order()
        {
            let (lo, hi) = engine.presentation_world_bounds();
            let ready = waiting.iter().position(|(site, _)| {
                let name = &site.building.template;
                world.player_satisfies_build_prerequisites(player, name)
                    && shortfall(engine, name).is_none()
                    && frame.objects.iter().any(|o| {
                        crate::cnc_game_engine::selection::modern_idle_builder(frame, o)
                            && crate::cnc_game_engine::quick_build::local_job_cost(
                                o.position,
                                site.position,
                                hi - lo,
                                0,
                            )
                            .is_some()
                            && world.host_object(o.id).is_some_and(|unit| {
                                world.receiving_build_authorized(unit, name, "DOZER_CONSTRUCT")
                                    == Some(true)
                            })
                            && world.can_make_unit_for_place(o.id, name)
                                == game_engine::common::system::build_assistant::CanMakeType::Ok
                    })
            });
            if let Some(i) = ready {
                let (site, _) = waiting.remove(i);
                let selected = engine.ui_selected_ids(player);
                if engine.queue_layout_sites(&[(
                    site.building.template.clone(),
                    site.building.facing,
                    site.position,
                )])[0]
                {
                    self.schedule.add(&site, now);
                } else {
                    let label = engine.hud_template_label(&site.building.template);
                    engine.host_push_info_message(&format!("{label} blocked · Returned to plan"));
                    self.remember();
                    self.staged.push(site);
                }
                engine.host_set_selection_no_sound(player, selected);
                return;
            }
        }
        let mut order = None;
        let mut skipped = 0;
        let mut unstarted = Vec::new();
        self.schedule.factories.retain_mut(|plan| {
            if now > plan.deadline {
                skipped += plan.site.jobs.len();
                return false;
            }
            if order.is_some() {
                return true;
            }
            let target = frame.objects.iter().find(|o| {
                o.is_structure
                    && frame.is_owned_by_local(o)
                    && !o.destroyed
                    && !o.sold
                    && o.template_name == plan.site.building.template
                    && plan.producer.map_or_else(
                        || {
                            (o.position - plan.site.position)
                                .with_y(0.)
                                .length_squared()
                                <= 25.
                        },
                        |id| id == o.id,
                    )
            });
            let Some(target) = target else {
                if plan.producer.is_some() {
                    // Let the player decide whether to rebuild a lost factory.
                    unstarted.push(plan.site.clone());
                    return false;
                }
                if missing_foundation(
                    &mut plan.missing_since,
                    engine.planned_orders.site_waiting_at(plan.site.position),
                    now,
                ) {
                    unstarted.push(plan.site.clone());
                    return false;
                }
                return true;
            };
            plan.producer = Some(target.id);
            if target.under_construction {
                return true;
            }
            let Some(job) = plan.site.jobs.first() else {
                return false;
            };
            match decide(engine, target.id, job) {
                Decision::Wait => return true,
                Decision::Skip => skipped += 1,
                Decision::Research(source, name) => {
                    order = Some((source, Job::Upgrade(name)));
                    // Keep the dependent unit until the unlock has completed.
                    if matches!(job, Job::Unit(_)) {
                        return true;
                    }
                }
                Decision::Train(name) => order = Some((target.id, Job::Unit(name))),
            }
            plan.site.jobs.remove(0);
            !plan.site.jobs.is_empty()
        });
        if !unstarted.is_empty() {
            self.remember();
            self.staged.extend(unstarted);
            engine.host_push_info_message("Site unavailable · Remaining orders returned to plan");
        }
        if skipped > 0 {
            engine.host_push_info_message(&format!("Blueprint · {skipped} unavailable or expired"));
        }
        if let Some((id, job)) = order {
            let selected = engine.ui_selected_ids(player);
            engine.host_admit_selection_command(player, vec![id], false);
            match job {
                Job::Unit(name) => engine.admit_training(player, vec![id], &name, 1),
                Job::Upgrade(upgrade_name) => {
                    engine.host_queue_command(crate::command_system::GameCommand {
                        command_type: crate::command_system::CommandType::QueueUpgrade {
                            upgrade_name,
                        },
                        player_id: player,
                        command_id: 0,
                        timestamp: crate::platform::wall_time_now(),
                        selected_units: vec![id],
                        modifier_keys: Default::default(),
                    })
                }
            }
            engine.host_admit_selection_command(player, selected, false);
        }
    }
}

#[derive(Clone)]
pub(super) struct PlannedIcon {
    pub name: String,
    pub detail: String,
    pub quantity: usize,
    pub art: Option<String>,
}

fn groups(mut jobs: &[Job]) -> impl Iterator<Item = (&Job, usize)> {
    std::iter::from_fn(move || {
        let job = jobs.first()?;
        let count = jobs.iter().take_while(|next| *next == job).count();
        jobs = &jobs[count..];
        Some((job, count))
    })
}

impl Schedule {
    pub(super) fn icons(&self, engine: &CnCGameEngine) -> Vec<PlannedIcon> {
        let mut icons = Vec::new();
        let world = &engine.game_logic;
        let mut sites = self
            .waiting
            .iter()
            .map(|(site, _)| (site, true))
            .chain(self.factories.iter().map(|p| (&p.site, false)))
            .collect::<Vec<_>>();
        // Display buildable sites before the ones still waiting on tech.
        sites.sort_by_key(|(site, waiting)| {
            *waiting
                && !world.player_satisfies_build_prerequisites(
                    engine.current_player_id,
                    &site.building.template,
                )
        });
        for (site, waiting) in sites {
            let factory = engine.hud_template_label(&site.building.template);
            if waiting {
                let name = &site.building.template;
                let unlocked =
                    world.player_satisfies_build_prerequisites(engine.current_player_id, name);
                icons.push(PlannedIcon {
                    name: factory.clone(),
                    detail: if !unlocked {
                        "Waiting for required buildings".into()
                    } else if let Some(needed) = shortfall(engine, name) {
                        let extra = super::super::native_bar::formatted_supplies(needed);
                        if reserve(engine) > 0 {
                            format!("Needs {extra} more to keep your reserve")
                        } else {
                            format!("Needs {extra} more")
                        }
                    } else {
                        "Waiting for a nearby idle builder".into()
                    },
                    quantity: 1,
                    art: world.planned_cameo(name),
                });
            }
            for (job, quantity) in groups(&site.jobs) {
                let (name, action, art) = match job {
                    Job::Unit(n) => (n, "Train", world.planned_cameo(n)),
                    Job::Upgrade(n) => (
                        n,
                        "Research",
                        world
                            .upgrade_template(n)
                            .map(|u| u.get_button_image_name().to_string()),
                    ),
                };
                let needed = match job {
                    Job::Unit(_) => shortfall(engine, name),
                    Job::Upgrade(_) => world.upgrade_template(name).and_then(|upgrade| {
                        let cash = world
                            .get_player(engine.current_player_id)?
                            .resources
                            .supplies;
                        let price = upgrade.get_cost().max(0) as u32;
                        let keep = reserve(engine);
                        (!within_budget(cash, price, keep))
                            .then(|| u64::from(price) + u64::from(keep) - u64::from(cash))
                    }),
                };
                let mut detail = format!("{action} at {factory} when ready");
                if let Some(needed) = needed {
                    let extra = super::super::native_bar::formatted_supplies(needed);
                    detail.push_str(&format!("\nNeeds {extra} more"));
                    if reserve(engine) > 0 {
                        detail.push_str(" to keep your reserve");
                    }
                }
                icons.push(PlannedIcon {
                    name: engine.hud_template_label(name),
                    detail,
                    quantity,
                    art,
                });
            }
        }
        icons
    }
}

#[test]
fn blueprint_groups_repeats_without_reordering_research() {
    let unit = Job::Unit("Raptor".into());
    let jobs = [
        unit.clone(),
        unit.clone(),
        Job::Upgrade("Armor".into()),
        unit,
    ];
    assert_eq!(
        groups(&jobs).collect::<Vec<_>>(),
        vec![(&jobs[0], 2), (&jobs[2], 1), (&jobs[3], 1)]
    );
}

// The companion owns staged sites and production jobs. Its deferred builds
// also let older saves, or a site that lost its builder, find a new worker.
#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::cnc_game_engine) struct SavedPlans {
    save_date: std::time::SystemTime,
    archive_crc: u32,
    player: u32,
    staged: Vec<Site>,
    schedule: Schedule,
}

fn archive_crc(path: &std::path::Path) -> std::io::Result<u32> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = crc32fast::Hasher::new();
    let mut buf = [0; 32768];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hash.finalize());
        }
        hash.update(&buf[..n]);
    }
}

impl SavedPlans {
    pub(in crate::cnc_game_engine) fn encode_for_archive(mut self, archive: &[u8]) -> std::io::Result<Vec<u8>> {
        self.archive_crc = crc32fast::hash(archive);
        Ok(serde_json::to_vec(&self)?)
    }


    fn read(path: &std::path::Path, date: std::time::SystemTime, player: u32) -> Option<Self> {
        let companion = path.with_extension("plans.json");
        if std::fs::metadata(&companion).ok()?.len() > 4 * 1024 * 1024 {
            return None;
        }
        let saved: Self = serde_json::from_slice(&std::fs::read(companion).ok()?).ok()?;
        (saved.save_date == date
            && saved.player == player
            && saved.archive_crc == archive_crc(path).ok()?)
        .then_some(saved)
    }

    fn defer_construction(&mut self, name: &str, facing: f32, position: Vec3, now: u64) {
        let site = self.schedule.take_unstarted(name, facing, position);
        self.schedule.waiting.push((site, now + 30 * 600));
    }
}

impl Schedule {
    // A construction site keeps its identity when terrain height changes.
    // Use the same key when saving, restoring and returning a lost builder's jobs.
    fn site_key(name: &str, position: Vec3) -> (&str, u32, u32) {
        (name, position.x.to_bits(), position.z.to_bits())
    }

    /// First clicks are in the world's input queue. Shift follow-ups wait
    /// in the native plan. Both may carry production jobs in this companion.
    fn admitted_site<'a>(
        world: &GameLogic,
        command: &'a crate::command_system::GameCommand,
        player: u32,
    ) -> Option<(&'a str, f32, Vec3)> {
        let crate::command_system::CommandType::DozerConstruct {
            template_name, location, orientation,
        } = &command.command_type else { return None };
        if command.player_id != player || command.selected_units.is_empty() {
            return None;
        }
        // Never turn a rejected order into a fresh job for a different
        // builder when the corresponding world queue is restored.
        crate::command_executor::pending_command_player(world, command)?;
        Some((template_name.as_str(), *orientation, *location))
    }

    /// The original builder already has these orders. Keep only the factory's
    /// production list. Legacy saves with neither queue keep all deferred sites.
    fn resume_queued_builds<'a>(&mut self, builds: impl Iterator<Item = (&'a str, f32, Vec3)>) {
        if self.waiting.is_empty() {
            return;
        }
        let queued: std::collections::HashSet<_> = builds
            .map(|(name, _, p)| Self::site_key(name, p))
            .collect();
        if queued.is_empty() {
            return;
        }
        for (site, deadline) in self.waiting.extract_if(.., |(site, _)| {
            queued.contains(&Self::site_key(&site.building.template, site.position))
        }) {
            if !site.jobs.is_empty() {
                self.factories.push(ProductionPlan {
                    site,
                    producer: None,
                    missing_since: None,
                    deadline,
                });
            }
        }
    }

    fn take_unstarted(&mut self, name: &str, facing: f32, position: Vec3) -> Site {
        // A factory waiting in a builder's Shift queue also owns its future
        // production list. Restore that site once, with its orders attached.
        let key = Self::site_key(name, position);
        let pending = self.factories.iter().position(|plan| {
            plan.producer.is_none()
                && Self::site_key(&plan.site.building.template, plan.site.position) == key
        });
        pending
            .map(|i| self.factories.remove(i).site)
            .unwrap_or_else(|| Site {
                building: Building {
                    template: name.to_owned(),
                    facing,
                },
                position,
                jobs: Vec::new(),
            })
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn return_build_to_plan(
        &mut self,
        name: String,
        facing: f32,
        position: Vec3,
    ) {
        let plans = &mut self.build_plans;
        plans.observe(
            self.host_direct_visual_world_epoch,
            self.current_player_id,
            self.game_logic.get_current_frame() as u32,
        );
        let site = plans.schedule.take_unstarted(&name, facing, position);
        plans.remember();
        plans.staged.push(site);
        self.host_push_info_message("Builder lost · Order returned to construction plan");
    }

    pub(in crate::cnc_game_engine) fn save_pending_plans(
        &self,
        path: &std::path::Path,
        save_date: std::time::SystemTime,
    ) {
        let companion = path.with_extension("plans.json");
        let Some(mut saved) = self.capture_pending_plans(save_date) else {
            let _ = std::fs::remove_file(companion);
            return;
        };
        let mut write = || -> std::io::Result<()> {
            saved.archive_crc = archive_crc(path)?;
            crate::save_load::replace_save_file(&companion, &serde_json::to_vec(&saved)?)
        };
        if let Err(err) = write() {
            log::warn!("Could not save pending construction: {err}");
        }
    }

    fn unstarted_builds(&self) -> impl Iterator<Item = (&str, f32, Vec3)> {
        self.game_logic.command_queue.iter()
            .filter_map(|order| Schedule::admitted_site(&self.game_logic, order, self.current_player_id))
            .chain(self.planned_orders.pending_buildings())
    }

    pub(in crate::cnc_game_engine) fn capture_pending_plans(
        &self,
        save_date: std::time::SystemTime,
    ) -> Option<SavedPlans> {
        let plans = &self.build_plans;
        let player = self.current_player_id;
        if !self.modern_production_enabled()
            || (plans.staged.is_empty()
                && plans.schedule.count() == 0
                && self.unstarted_builds().next().is_none())
        {
            return None;
        }
        let mut saved = SavedPlans {
            save_date,
            archive_crc: 0,
            player,
            staged: plans.staged.clone(),
            schedule: plans.schedule.clone(),
        };
        for (name, facing, position) in self.unstarted_builds() {
            saved.defer_construction(
                name,
                facing,
                position,
                self.game_logic.get_current_frame(),
            );
        }
        Some(saved)
    }

    pub(in crate::cnc_game_engine) fn restore_pending_plans(
        &mut self,
        path: &std::path::Path,
        date: std::time::SystemTime,
    ) {
        if !self.modern_production_enabled() {
            return;
        }
        let player = self.current_player_id;
        let Some(mut saved) = SavedPlans::read(path, date, player) else {
            return;
        };
        saved.schedule.resume_queued_builds(self.unstarted_builds());
        self.build_plans = BuildPlans {
            session: Some((self.host_direct_visual_world_epoch, player)),
            staged: saved.staged,
            schedule: saved.schedule,
            ..Default::default()
        };
    }
}

#[test]
fn blueprint_save_reunites_queued_factory_and_jobs_and_rejects_overwrites() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("a.sav");
    std::fs::write(&path, b"first").unwrap();
    let date = std::time::SystemTime::UNIX_EPOCH;
    let mut saved = SavedPlans {
        save_date: date,
        archive_crc: archive_crc(&path).unwrap(),
        player: 1,
        staged: Vec::new(),
        schedule: Schedule::default(),
    };
    let site = Site {
        building: Building {
            template: "Factory".into(),
            facing: 1.,
        },
        position: Vec3::X,
        jobs: vec![Job::Unit("Worker".into())],
    };
    saved.schedule.add(&site, 10);
    saved.defer_construction("Factory", 1., Vec3::X, 10);
    std::fs::write(
        path.with_extension("plans.json"),
        serde_json::to_vec(&saved).unwrap(),
    )
    .unwrap();
    let mut loaded = SavedPlans::read(&path, date, 1).unwrap();
    loaded.schedule.resume_queued_builds(std::iter::empty());
    assert!(loaded.schedule.factories.is_empty());
    assert_eq!(loaded.schedule.waiting[0].0, site);
    let deadline = loaded.schedule.waiting[0].1;
    loaded.defer_construction("Power", 0., Vec3::Z, 10);
    loaded.defer_construction("Factory", 0., Vec3::X * 100., 10);
    use crate::game_logic::{Player, Team, ThingTemplate};
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Local", true));
    world.add_player(Player::new(2, Team::USA, "Other", false));
    let mut template = ThingTemplate::new("Builder");
    template.set_health(100.);
    world.templates.insert(template.name.clone(), template);
    let [mine, other] = [1, 2].map(|owner| {
        world.create_object_for_player("Builder", owner, Vec3::ZERO).unwrap()
    });
    let first = crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DozerConstruct {
            template_name: "Factory".into(), orientation: 1., location: Vec3::X.with_y(4.),
        },
        player_id: 1, command_id: 0, timestamp: date,
        selected_units: vec![mine],
        modifier_keys: Default::default(),
    };
    assert!(Schedule::admitted_site(&world, &first, 2).is_none());
    let missing = ObjectId(200_000);
    for selection in [vec![], vec![other], vec![mine, other], vec![missing]] {
        let invalid = crate::command_system::GameCommand { selected_units: selection, ..first.clone() };
        assert!(Schedule::admitted_site(&world, &invalid, 1).is_none());
    }
    let queued = [Schedule::admitted_site(&world, &first, 1).unwrap(), ("Power", 0., Vec3::Z)];
    for _ in 0..2 {
        loaded.schedule.resume_queued_builds(queued.into_iter());
        assert_eq!(loaded.schedule.waiting.len(), 1);
        assert_eq!(loaded.schedule.waiting[0].0.position, Vec3::X * 100.);
        assert_eq!(loaded.schedule.factories.len(), 1);
        assert_eq!(loaded.schedule.factories[0].site, site);
        assert_eq!(loaded.schedule.factories[0].deadline, deadline);
    }
    // Losing the builder after loading must return the original jobs,
    // even if the ground under the queued site has moved.
    assert_eq!(loaded.schedule.take_unstarted("Factory", 1., Vec3::X.with_y(4.)), site);
    assert!(loaded.schedule.factories.is_empty());
    assert!(SavedPlans::read(&path, date, 2).is_none());
    std::fs::write(&path, b"second").unwrap();
    assert!(SavedPlans::read(&path, date, 1).is_none());
}

pub(super) fn estimate(engine: &CnCGameEngine, sites: &[Site]) -> (String, String) {
    let world = &engine.game_logic;
    let mut cost = 0u64;
    let mut time = 0f32;
    let mut jobs = 0;
    let mut unknown = false;
    for site in sites {
        let entries = std::iter::once((site.building.template.as_str(), false)).chain(
            site.jobs.iter().map(|j| match j {
                Job::Unit(n) => (n.as_str(), false),
                Job::Upgrade(n) => (n.as_str(), true),
            }),
        );
        jobs += site.jobs.len();
        for (name, research) in entries {
            let entry = if research {
                world
                    .upgrade_template(name)
                    .map(|u| (u.get_cost().max(0) as u32, u.get_build_time()))
            } else {
                world.get_templates().get(name).map(|t| {
                    (
                        world.modified_build_cost_supplies(
                            engine.current_player_id,
                            name,
                            t.build_cost.supplies,
                        ),
                        t.build_time,
                    )
                })
            };
            if let Some((price, seconds)) = entry {
                cost += u64::from(price);
                time += seconds.max(0.);
            } else {
                unknown = true;
            }
        }
    }
    let label = if unknown {
        "Queue layout".into()
    } else {
        format!(
            "Queue {}",
            super::super::native_bar::formatted_supplies(cost)
        )
    };
    let mut detail = format!("{} sites · {jobs} follow-up orders", sites.len());
    if !unknown {
        let seconds = time.ceil() as u64;
        detail.push_str(&format!(
            " · {}m {:02}s in sequence",
            seconds / 60,
            seconds % 60
        ));
    }
    detail.push_str(
        "\nNearby builders can work in parallel. Extra research and travel are excluded.",
    );
    (label, detail)
}
