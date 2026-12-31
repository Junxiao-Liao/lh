use rust_i18n::t;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use mlua::{HookTriggers, Lua, VmState};
use tokio_util::sync::CancellationToken;

use super::error::LuaError;

const HOOK_INTERVAL: u32 = 10_000;

#[derive(Clone)]
pub(crate) struct InstructionBudget {
    budget: u64,
    spent: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    interrupt: Arc<AtomicBool>,
    cancel: Option<CancellationToken>,
    yields: bool,
}

impl InstructionBudget {
    pub(crate) fn new(budget: u64, interrupt: Arc<AtomicBool>) -> Self {
        Self {
            budget,
            spent: Arc::new(AtomicU64::new(0)),
            exceeded: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            interrupt,
            cancel: None,
            yields: false,
        }
    }

    pub(crate) fn for_async_call(budget: u64, cancel: CancellationToken) -> Self {
        Self {
            yields: true,
            ..Self::for_blocking_call(budget, cancel)
        }
    }

    pub(crate) fn for_blocking_call(budget: u64, cancel: CancellationToken) -> Self {
        Self {
            cancel: Some(cancel),
            ..Self::new(budget, Arc::default())
        }
    }

    fn is_interrupted(&self) -> bool {
        self.interrupt.load(Ordering::Relaxed)
            || self
                .cancel
                .as_ref()
                .is_some_and(CancellationToken::is_cancelled)
    }

    pub(crate) fn install(&self, lua: &Lua) -> Result<(), LuaError> {
        let budget = self.clone();
        lua.set_global_hook(
            HookTriggers::new().every_nth_instruction(HOOK_INTERVAL),
            move |_lua, _debug| {
                if budget.is_interrupted() {
                    budget.cancelled.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::RuntimeError("cancelled".to_owned()));
                }
                let total = budget
                    .spent
                    .fetch_add(u64::from(HOOK_INTERVAL), Ordering::Relaxed)
                    + u64::from(HOOK_INTERVAL);
                if total > budget.budget {
                    budget.exceeded.store(true, Ordering::Relaxed);
                    return Err(mlua::Error::RuntimeError(
                        t!(super::strings::BUDGET_EXCEEDED).to_string(),
                    ));
                }
                Ok(if budget.yields {
                    VmState::Yield
                } else {
                    VmState::Continue
                })
            },
        )?;
        Ok(())
    }

    pub(crate) fn failure(&self) -> Option<LuaError> {
        if self.cancelled.load(Ordering::Relaxed) || self.is_interrupted() {
            return Some(LuaError::Cancelled);
        }
        if self.exceeded.load(Ordering::Relaxed) {
            return Some(LuaError::Budget);
        }
        None
    }
}
