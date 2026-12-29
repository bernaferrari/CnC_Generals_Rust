//! Only the host advances physics and computes results. No guest imports or WASI.
use crate::{
    Agent, Command, Grid,
    evaluation::{self, Resources},
    wire,
};
use std::{io::Read, path::Path};
use wasmtime::{
    Config, Engine, Instance, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

const MODULE_LIMIT: u64 = 4 * 1024 * 1024;
const INIT_FUEL: u64 = 100_000_000;
const FUEL_PER_UNIT: u64 = 50_000;
const TICK_FUEL: u64 = 100_000_000;
const FIRST_TICK_FUEL: u64 = 400_000_000;

pub struct Judge(Module);

impl Judge {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(MODULE_LIMIT + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        Self::compile(&bytes)
    }

    fn compile(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MODULE_LIMIT {
            return Err("module exceeds 4 MiB".into());
        }
        let mut config = Config::new();
        config
            .consume_fuel(true)
            .cranelift_nan_canonicalization(true)
            .wasm_memory64(false);
        let engine = Engine::new(&config).map_err(|e| e.to_string())?;
        let module = Module::from_binary(&engine, bytes).map_err(|e| e.to_string())?;
        if module.imports().next().is_some() {
            return Err("solver imports are forbidden".into());
        }
        Ok(Self(module))
    }

    pub fn run(
        &self,
        scene: &crate::Scene,
        seed: u64,
        replay: Option<&mut crate::replay::Replay>,
    ) -> Result<evaluation::Report, String> {
        // Older adapters treat all unknown class IDs as infantry.
        if scene
            .agents
            .iter()
            .any(|a| matches!(a.kind, crate::Kind::LightTank | crate::Kind::HeavyTank))
            && !matches!(self.0.get_export("armor_v1"), Some(wasmtime::ExternType::Func(f)) if f.params().len() == 0 && f.results().len() == 0)
        {
            return Err("mixed armor requires the armor_v1 export. Rebuild this solver with the current adapter.".into());
        }
        let mut resources = Resources::default();
        let mut report = evaluation::try_run(scene, seed, self.planner(&mut resources), replay)?;
        report.resources = resources;
        Ok(report)
    }

    /// Instantiation, terrain copy and initialization are charged to tick zero.
    fn planner<'a>(
        &'a self,
        resources: &'a mut Resources,
    ) -> impl FnMut(u32, &Grid, &[Agent], &mut [Command]) -> Result<(), String> + 'a {
        let mut session = None;
        move |tick, grid, agents, out| {
            if tick == 0 {
                session = Some(
                    Session::start(&self.0, grid, agents.len())
                        .map_err(|e| format!("initialization: {e:#}"))?,
                );
            }
            session
                .as_mut()
                .ok_or("missing initialization")?
                .step(tick, grid, agents, out, resources)
        }
    }
}

struct Session {
    store: Store<StoreLimits>,
    memory: Memory,
    handle: u32,
    offset: usize,
    terrain: TypedFunc<u32, ()>,
    revision: Option<u32>,
    plan: TypedFunc<(u32, u32), ()>,
    io: Vec<u8>,
}

impl Session {
    fn start(module: &Module, grid: &Grid, n: usize) -> wasmtime::Result<Self> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(64 * 1024 * 1024)
            .table_elements(16384)
            .tables(1)
            .instances(1)
            .memories(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(module.engine(), limits);
        store.limiter(|limits| limits);
        store.set_fuel(INIT_FUEL)?;
        let instance = Instance::new(&mut store, module, &[])?;
        let create = instance.get_typed_func::<(u32, u32, u32, f32), u32>(&mut store, "create")?;
        let buffer = instance.get_typed_func::<u32, u32>(&mut store, "buffer")?;
        let terrain = instance.get_typed_func::<u32, ()>(&mut store, "terrain")?;
        let plan = instance.get_typed_func::<(u32, u32), ()>(&mut store, "plan_v4")?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| wasmtime::Error::msg("missing memory"))?;
        let handle = create.call(
            &mut store,
            (n as u32, grid.width as u32, grid.height as u32, grid.cell),
        )?;
        let offset = buffer.call(&mut store, handle)? as usize;
        Ok(Self {
            store,
            memory,
            handle,
            offset,
            terrain,
            revision: None,
            plan,
            io: vec![0; n * wire::RECORD],
        })
    }

    fn step(
        &mut self,
        tick: u32,
        grid: &Grid,
        agents: &[Agent],
        out: &mut [Command],
        resources: &mut Resources,
    ) -> Result<(), String> {
        for (bytes, actor) in self
            .io
            .as_chunks_mut::<{ wire::RECORD }>()
            .0
            .iter_mut()
            .zip(agents)
        {
            wire::encode(actor, bytes);
        }
        let fixed = if tick == 0 {
            FIRST_TICK_FUEL
        } else {
            TICK_FUEL
        };
        let init = if tick == 0 {
            INIT_FUEL - self.store.get_fuel().map_err(|e| e.to_string())?
        } else {
            0
        };
        let budget = fixed.max(agents.len() as u64 * FUEL_PER_UNIT);
        self.store.set_fuel(budget).map_err(|e| e.to_string())?;
        if self.revision != Some(grid.revision) {
            self.memory
                .write(&mut self.store, self.offset, &wire::terrain(grid))
                .map_err(|e| e.to_string())?;
            self.terrain
                .call(&mut self.store, self.handle)
                .map_err(|e| format!("terrain at tick {tick}: {e:#}"))?;
            self.revision = Some(grid.revision);
        }
        self.memory
            .write(&mut self.store, self.offset, &self.io)
            .map_err(|e| e.to_string())?;
        self.plan
            .call(&mut self.store, (self.handle, tick))
            .map_err(|e| format!("tick {tick}: {e:#}"))?;
        let fuel = init + budget - self.store.get_fuel().map_err(|e| e.to_string())?;
        resources.fuel += fuel;
        resources.peak_tick_fuel = resources.peak_tick_fuel.max(fuel);
        let bytes = self.memory.data_size(&self.store);
        if tick == 0 {
            resources.first_tick_memory_bytes = bytes;
        }
        resources.peak_memory_bytes = resources.peak_memory_bytes.max(bytes);
        let reply = &mut self.io[..out.len() * wire::COMMAND];
        self.memory
            .read(&self.store, self.offset, reply)
            .map_err(|e| e.to_string())?;
        for (cmd, bytes) in out
            .iter_mut()
            .zip(reply.as_chunks::<{ wire::COMMAND }>().0.iter())
        {
            cmd.velocity.x = f32::from_le_bytes(bytes[..4].try_into().unwrap());
            cmd.velocity.y = f32::from_le_bytes(bytes[4..8].try_into().unwrap());
            cmd.reverse = match u32::from_le_bytes(bytes[8..].try_into().unwrap()) {
                0 => false,
                1 => true,
                _ => return Err(format!("invalid reverse flag at tick {tick}")),
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios;

    fn run(body: &str, pages: u32, offset: i32) -> Result<(), String> {
        let bytes = wat::parse_str(format!(
            r#"(module
          (memory (export "memory") {pages})
          (func (export "create") (param i32 i32 i32 f32) (result i32) i32.const 1)
          (func (export "buffer") (param i32) (result i32) i32.const {offset})
          (func (export "terrain") (param i32))
          (func (export "plan_v4") (param i32 i32) i32.const 0 i32.const 0 i32.const 240 memory.fill {body})
        )"#
        ))
        .unwrap();
        let engine = Judge::compile(&bytes)?;
        let scene = scenarios::build("open", 0).unwrap();
        engine.run(&scene, 0, None).map(|_| ())
    }

    #[test]
    fn armor_requires_explicit_support_for_the_new_classes() {
        let mut scene = scenarios::build("open", 0).unwrap();
        scene.agents[0].kind = crate::Kind::HeavyTank;
        for module in [
            "(module)",
            r#"(module (func (export "armor_v1") (param i32)))"#,
        ] {
            let judge = Judge::compile(&wat::parse_str(module).unwrap()).unwrap();
            let err = judge.run(&scene, 0, None).err().unwrap();
            assert!(err.contains("armor_v1"), "{err}");
        }
    }

    #[test]
    fn guest_observes_road_revisions_before_planning_and_starts_fresh_each_run() {
        let mut scene = scenarios::build("open", 137).unwrap();
        scene.ticks = 20;
        for (tick, blocked) in [(3, true), (8, false)] {
            scene.rules.changes.push(scenarios::TerrainChange {
                tick,
                blocked,
                cells: vec![0],
            });
        }
        let size = scene.grid.blocked.len();
        let bytes=wat::parse_str(format!(r#"(module
            (memory (export "memory") 1)
            (global $revision (mut i32) (i32.const -1))
            (func (export "create") (param i32 i32 i32 f32) (result i32) i32.const 1)
            (func (export "buffer") (param i32) (result i32) i32.const 0)
            (func (export "terrain") (param i32)
                global.get $revision i32.const 1 i32.add global.set $revision
                i32.const {size} i32.load global.get $revision i32.ne if unreachable end
                i32.const 0 i32.load8_u global.get $revision i32.const 1 i32.and i32.ne if unreachable end)
            (func (export "plan_v4") (param i32) (param $t i32)
                local.get $t i32.const 3 i32.ge_u
                local.get $t i32.const 8 i32.ge_u
                i32.add global.get $revision i32.ne if unreachable end
                i32.const 0 i32.const 0 i32.const 240 memory.fill)
        )"#)).unwrap();
        let judge = Judge::compile(&bytes).unwrap();
        let first = judge.run(&scene, 137, None).unwrap();
        let second = judge.run(&scene, 137, None).unwrap();
        assert_eq!(first.outcome, second.outcome);
        assert_eq!(first.resources.peak_memory_bytes, 65536);
        assert_eq!(first.resources.first_tick_memory_bytes, 65536);
        assert!(first.resources.peak_tick_fuel > 0);
        assert!(first.resources.fuel > first.resources.peak_tick_fuel);
        assert_eq!(first.resources.fuel, second.resources.fuel);
    }

    #[test]
    fn rejects_oversized_modules_and_host_imports() {
        assert!(Judge::compile(&vec![0; MODULE_LIMIT as usize + 1]).is_err());
        let bytes = wat::parse_str(r#"(module (import "env" "read" (func)))"#).unwrap();
        assert!(Judge::compile(&bytes).err().unwrap().contains("imports"));
    }

    #[test]
    fn rejects_bad_memory_and_commands_and_recovers_for_next_guest() {
        assert!(run("", 1025, 0).is_err());
        assert!(run("", 1, -1).is_err());
        assert!(
            run("i32.const 0 f32.const nan f32.store", 1, 0)
                .unwrap_err()
                .contains("non-finite command")
        );
        assert!(run("unreachable", 1, 0).unwrap_err().contains("tick 0"));
        assert!(
            run("i32.const 8 i32.const 2 i32.store", 1, 0)
                .unwrap_err()
                .contains("reverse flag")
        );
        assert!(run("", 1, 0).is_ok());
    }

    #[test]
    fn work_budget_terminates_a_nonreturning_plan() {
        assert!(run("(loop br 0)", 1, 0).unwrap_err().contains("fuel"));
    }
}
