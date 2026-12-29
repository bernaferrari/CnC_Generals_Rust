//! Only the host advances physics and computes results. No guest imports or WASI.
use crate::{Agent, Command, Grid, wire};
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

    /// Instantiation, terrain copy and initialization are charged to tick zero.
    pub fn planner(
        &self,
    ) -> impl FnMut(u32, &Grid, &[Agent], &mut [Command]) -> Result<(), String> + '_ {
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
                .step(tick, agents, out)
        }
    }
}

struct Session {
    store: Store<StoreLimits>,
    memory: Memory,
    handle: u32,
    offset: usize,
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
        let plan = instance.get_typed_func::<(u32, u32), ()>(&mut store, "plan")?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| wasmtime::Error::msg("missing memory"))?;
        let handle = create.call(
            &mut store,
            (n as u32, grid.width as u32, grid.height as u32, grid.cell),
        )?;
        let offset = buffer.call(&mut store, handle)? as usize;
        let tiles: Vec<_> = grid.blocked.iter().map(|&b| u8::from(b)).collect();
        memory
            .write(&mut store, offset, &tiles)
            .map_err(|e| wasmtime::Error::msg(e.to_string()))?;
        terrain.call(&mut store, handle)?;
        Ok(Self {
            store,
            memory,
            handle,
            offset,
            plan,
            io: vec![0; n * wire::RECORD],
        })
    }

    fn step(&mut self, tick: u32, agents: &[Agent], out: &mut [Command]) -> Result<(), String> {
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
        self.store
            .set_fuel(fixed.max(agents.len() as u64 * FUEL_PER_UNIT))
            .map_err(|e| e.to_string())?;
        self.memory
            .write(&mut self.store, self.offset, &self.io)
            .map_err(|e| e.to_string())?;
        self.plan
            .call(&mut self.store, (self.handle, tick))
            .map_err(|e| format!("tick {tick}: {e:#}"))?;
        let reply = &mut self.io[..out.len() * wire::COMMAND];
        self.memory
            .read(&self.store, self.offset, reply)
            .map_err(|e| e.to_string())?;
        for (cmd, bytes) in out
            .iter_mut()
            .zip(reply.as_chunks::<{ wire::COMMAND }>().0.iter())
        {
            cmd.velocity.x = f32::from_le_bytes(bytes[..4].try_into().unwrap());
            cmd.velocity.y = f32::from_le_bytes(bytes[4..].try_into().unwrap());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{evaluation, scenarios};

    fn run(body: &str, pages: u32, offset: i32) -> Result<(), String> {
        let bytes = wat::parse_str(format!(
            r#"(module
          (memory (export "memory") {pages})
          (func (export "create") (param i32 i32 i32 f32) (result i32) i32.const 1)
          (func (export "buffer") (param i32) (result i32) i32.const {offset})
          (func (export "terrain") (param i32))
          (func (export "plan") (param i32 i32) {body})
        )"#
        ))
        .unwrap();
        let engine = Judge::compile(&bytes)?;
        let scene = scenarios::build("open", 0).unwrap();
        evaluation::try_run(&scene, 0, engine.planner(), None).map(|_| ())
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
        assert!(run("", 1, 0).is_ok());
    }

    #[test]
    fn work_budget_terminates_a_nonreturning_plan() {
        assert!(run("(loop br 0)", 1, 0).unwrap_err().contains("fuel"));
    }
}
