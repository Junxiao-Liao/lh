use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use mlua::{HookTriggers, Lua, VmState};

use super::error::LuaError;

const HOOK_INTERVAL: u32 = 10_000;

#[derive(Clone)]
pub struct InstructionBudget {
    budget: u64,
    spent: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    interrupt: Arc<AtomicBool>,
}

impl InstructionBudget {
    pub fn new(budget: u64, interrupt: Arc<AtomicBool>) -> Self {
        Self {
            budget,
            spent: Arc::new(AtomicU64::new(0)),
            exceeded: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            interrupt,
        }
    }

    pub fn reset(&self) {
        self.spent.store(0, Ordering::Relaxed);
        self.exceeded.store(false, Ordering::Relaxed);
        self.cancelled.store(false, Ordering::Relaxed);
    }

    pub fn install(&self, lua: &Lua) -> Result<(), LuaError> {
        let spent = Arc::clone(&self.spent);
        let exceeded = Arc::clone(&self.exceeded);
        let cancelled = Arc::clone(&self.cancelled);
        let interrupt = Arc::clone(&self.interrupt);
        let budget = self.budget;
        lua.set_global_hook(
            HookTriggers::new().every_nth_instruction(HOOK_INTERVAL),
            move |_lua, _debug| {
                if interrupt.load(Ordering::Relaxed) {
                    cancelled.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::RuntimeError("cancelled".to_string()));
                }
                let total = spent.fetch_add(u64::from(HOOK_INTERVAL), Ordering::Relaxed)
                    + u64::from(HOOK_INTERVAL);
                if total > budget {
                    exceeded.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::RuntimeError(
                        "instruction budget exceeded".to_string(),
                    ));
                }
                Ok(VmState::Continue)
            },
        )?;
        Ok(())
    }

    pub fn failure(&self) -> Option<LuaError> {
        if self.cancelled.load(Ordering::Relaxed) || self.interrupt.load(Ordering::Relaxed) {
            return Some(LuaError::Cancelled);
        }
        if self.exceeded.load(Ordering::Relaxed) {
            return Some(LuaError::Budget);
        }
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::{Arc, atomic::AtomicBool};

    use mlua::{Lua, LuaOptions, StdLib};

    use super::{ super::error::LuaError, InstructionBudget};

    fn state(budget: u64, interrupt: Arc<AtomicBool>) -> (Lua, InstructionBudget) {
        let guard = InstructionBudget::new(budget, interrupt);
        let lua = Lua::new_with(
            StdLib::COROUTINE | StdLib::MATH,
            LuaOptions::new().catch_rust_panics(false),
        )
        .unwrap();
        guard.install(&lua).unwrap();
        (lua, guard)
    }

    #[test]
    fn a_runaway_loop_stops_at_the_budget() {
        let (lua, guard) = state(100_000, Arc::new(AtomicBool::new(false)));
        let result = lua.load("while true do end").exec();
        assert!(result.is_err());
        assert!(matches!(guard.failure(), Some(LuaError::Budget)));
    }

    #[test]
    fn a_short_script_runs_under_budget() {
        let (lua, guard) = state(10_000_000, Arc::new(AtomicBool::new(false)));
        lua.load("local x = 0 for i = 1, 100 do x = x + i end").exec().unwrap();
        assert!(guard.failure().is_none());
    }

    #[test]
    fn the_interrupt_flag_cancels() {
        let interrupt = Arc::new(AtomicBool::new(false));
        let (lua, guard) = state(1_000_000_000, Arc::clone(&interrupt));
        interrupt.store(true, std::sync::atomic::Ordering::Relaxed);
        let result = lua.load("while true do end").exec();
        assert!(result.is_err());
        assert!(matches!(guard.failure(), Some(LuaError::Cancelled)));
    }

    #[test]
    fn reset_clears_a_previous_failure() {
        let (lua, guard) = state(100_000, Arc::new(AtomicBool::new(false)));
        assert!(lua.load("while true do end").exec().is_err());
        guard.reset();
        assert!(guard.failure().is_none());
        lua.load("local x = 1").exec().unwrap();
    }

    #[test]
    fn coroutines_share_the_budget() {
        let (lua, guard) = state(200_000, Arc::new(AtomicBool::new(false)));
        let result = lua
            .load(
                "local co = coroutine.create(function() while true do end end) \
                 local ok, err = coroutine.resume(co) assert(ok, err)",
            )
            .exec();
        assert!(result.is_err());
        assert!(matches!(guard.failure(), Some(LuaError::Budget)));
    }
}