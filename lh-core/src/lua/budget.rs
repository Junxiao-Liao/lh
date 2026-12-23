use rust_i18n::t;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use mlua::{HookTriggers, Lua, VmState};

use super::error::LuaError;

const HOOK_INTERVAL: u32 = 10_000;

#[derive(Clone)]
pub(crate) struct InstructionBudget {
    budget: u64,
    spent: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    interrupt: Arc<AtomicBool>,
}

impl InstructionBudget {
    pub(crate) fn new(budget: u64, interrupt: Arc<AtomicBool>) -> Self {
        Self {
            budget,
            spent: Arc::new(AtomicU64::new(0)),
            exceeded: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            interrupt,
        }
    }

    pub(crate) fn reset(&self) {
        self.spent.store(0, Ordering::Relaxed);
        self.exceeded.store(false, Ordering::Relaxed);
        self.cancelled.store(false, Ordering::Relaxed);
    }

    pub(crate) fn install(&self, lua: &Lua) -> Result<(), LuaError> {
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
                    return Err(mlua::Error::RuntimeError("cancelled".to_owned()));
                }
                let total = spent.fetch_add(u64::from(HOOK_INTERVAL), Ordering::Relaxed)
                    + u64::from(HOOK_INTERVAL);
                if total > budget {
                    exceeded.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::RuntimeError(
                        t!(super::strings::BUDGET_EXCEEDED).to_string(),
                    ));
                }
                Ok(VmState::Continue)
            },
        )?;
        Ok(())
    }

    pub(crate) fn failure(&self) -> Option<LuaError> {
        if self.cancelled.load(Ordering::Relaxed) || self.interrupt.load(Ordering::Relaxed) {
            return Some(LuaError::Cancelled);
        }
        if self.exceeded.load(Ordering::Relaxed) {
            return Some(LuaError::Budget);
        }
        None
    }
}
