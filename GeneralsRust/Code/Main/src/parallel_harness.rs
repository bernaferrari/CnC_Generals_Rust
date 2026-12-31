//! Experimental in-process headless skirmish harness.
//!
//! Definition sources are shared, while each instance owns a `GameLogic` and
//! publishes its services for startup and updates. This does not establish
//! isolation of the remaining ambient engine state. In particular, running
//! the harness concurrently is an isolation probe, not a guarantee.
//!
//! The Rust logic CRC is a partial determinism witness, not the retail C++
//! checksum or a complete representation of game state.

pub use crate::match_host::SkirmishObservation;
use crate::match_host::{HeadlessSkirmish, SharedSkirmishAssets};
// The sealed release candidate still imports the original path.
pub(crate) use crate::match_host::RetailWorldDefinitions;

/// Inputs that identify one instance's match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkirmishSpec {
    /// Unsigned bit pattern passed as C++ GameInfo's seed
    /// (`InitGameLogicRandom`).
    pub seed: u32,
    /// Logic frames to run after map load.
    pub frames: u32,
    /// Issue the scripted human orders ([`HumanOrders`]) for the human slot.
    pub human_orders: bool,
}

/// Real gameplay input for the golden config's human USA slot (player 0),
/// issued through the same `GameLogic::queue_command` path the UI uses:
/// before frame 1 the Command Center queues a Dozer (C++ MSG_QUEUE_UNIT_CREATE)
/// and the starting Dozer is ordered to build a Power Plant beside it (C++
/// MSG_DOZER_CONSTRUCT). The GLA slot is driven by its own skirmish AI.
pub struct HumanOrders;

impl HumanOrders {
    pub const PLAYER: u32 = 0;
    pub const PRODUCED_UNIT: &'static str = "AmericaVehicleDozer";
    pub const STRUCTURE: &'static str = "AmericaPowerPlant";
}

/// Initial observation and one observation after each logic step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkirmishTrace {
    pub spec: SkirmishSpec,
    pub initial: SkirmishObservation,
    pub frames: Vec<SkirmishObservation>,
}

impl HeadlessSkirmish {
    /// Issue [`HumanOrders`]; errors when the map start lacks the units.
    pub fn issue_human_orders(&mut self) -> Result<(), String> {
        use crate::command_system::CommandType;
        if self.frame() == 0 {
            return Err(
                "orders issued on logic frame 0 are never selected by DozerAIUpdate".into(),
            );
        }
        let player = HumanOrders::PLAYER;
        let center = *self
            .owned_ids(player, "AmericaCommandCenter")
            .first()
            .ok_or("human slot has no AmericaCommandCenter")?;
        let dozer = *self
            .owned_ids(player, HumanOrders::PRODUCED_UNIT)
            .first()
            .ok_or("human slot has no starting AmericaVehicleDozer")?;
        let center_at = self
            .logic()
            .host_objects()
            .registered_values()
            .find(|object| object.id == center)
            .map(|object| object.get_position())
            .ok_or("command center vanished")?;
        self.issue(
            player,
            1,
            vec![center],
            CommandType::QueueUnitCreate {
                template_name: HumanOrders::PRODUCED_UNIT.into(),
                quantity: 1,
            },
        );
        // First legal pad on rings around the Command Center (ground plane is
        // x/z), checked by the same C++ isLocationLegalToBuild residual the
        // placement UI uses.
        let site = (1..=8)
            .flat_map(|ring| {
                let distance = 40.0 + ring as f32 * 15.0;
                (0..12).map(move |step| {
                    let angle = step as f32 * std::f32::consts::TAU / 12.0;
                    glam::Vec3::new(angle.cos() * distance, 0.0, angle.sin() * distance)
                })
            })
            .map(|offset| center_at + offset)
            .find(|site| {
                self.logic().legal_build_code_at_for_builder(
                    crate::game_logic::Team::USA,
                    *site,
                    HumanOrders::STRUCTURE,
                    Some(dozer),
                ) == crate::game_logic::host_production_buildable_command_residual::LBC_OK
            })
            .ok_or("no legal Power Plant pad near the human Command Center")?;
        self.issue(
            player,
            2,
            vec![dozer],
            CommandType::DozerConstruct {
                template_name: HumanOrders::STRUCTURE.into(),
                location: site,
                // Match the authored angle used by legal_build_code_at_for_builder.
                orientation: self
                    .logic()
                    .placement_preview_facts(HumanOrders::STRUCTURE)
                    .0,
            },
        );
        Ok(())
    }
}

/// Run one instance to completion on the calling thread.
pub fn run_headless_skirmish(
    assets: &SharedSkirmishAssets,
    spec: SkirmishSpec,
) -> Result<SkirmishTrace, String> {
    let mut game = HeadlessSkirmish::start(assets, spec.seed)?;
    let initial = game.observe();
    if spec.human_orders {
        game.issue_human_orders()?;
    }
    let mut frames = Vec::with_capacity(spec.frames as usize);
    for _ in 0..spec.frames {
        let previous = game.frame();
        game.advance();
        let actual = game.frame();
        if actual != previous.wrapping_add(1) {
            return Err(format!(
                "expected one logic frame after {previous}, reached {actual}"
            ));
        }
        frames.push(game.observe());
    }
    Ok(SkirmishTrace {
        spec,
        initial,
        frames,
    })
}

/// Run specs on separate threads; results keep spec order.
/// A panicking instance is reported as an error for that instance only.
pub fn run_parallel_skirmishes(
    assets: &SharedSkirmishAssets,
    specs: &[SkirmishSpec],
) -> Vec<Result<SkirmishTrace, String>> {
    // Hold workers until all spawn attempts have completed. Unlike a barrier,
    // this also releases existing workers if spawning another thread fails.
    let start = parking_lot::RwLock::new(());
    let gate = start.write();
    std::thread::scope(|scope| {
        let handles: Vec<_> = specs
            .iter()
            .enumerate()
            .map(|(index, &spec)| {
                let start = &start;
                std::thread::Builder::new()
                    .name(format!("skirmish-{index}"))
                    .stack_size(HARNESS_THREAD_STACK)
                    .spawn_scoped(scope, move || {
                        drop(start.read());
                        run_headless_skirmish(assets, spec)
                    })
            })
            .collect();
        drop(gate);
        handles
            .into_iter()
            .enumerate()
            .map(|(index, handle)| {
                let handle =
                    handle.map_err(|error| format!("could not start instance {index}: {error}"))?;
                handle.join().unwrap_or_else(|payload| {
                    Err(format!("instance panicked: {}", panic_message(&*payload)))
                })
            })
            .collect()
    })
}

/// Debug builds recurse deeply through map load and AI; match the main thread.
pub(crate) const HARNESS_THREAD_STACK: usize = 64 * 1024 * 1024;

pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap_or_else(|| "<non-string panic>".into())
}
