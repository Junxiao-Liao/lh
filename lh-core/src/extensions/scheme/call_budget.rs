//! The per-handler call budget: a profiler that counts every procedure call
//! (including tail calls), checks the interrupt flag, and aborts the VM by
//! returning an error. A shared generation counter resets the count at each
//! event boundary so one persistent VM still budgets each handler separately;
//! shared flags let the host classify an abort after the worker unwinds.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use stak_vm::{Cons, Error, Heap, Memory, Profiler};

pub struct CallBudget {
    budget: u64,
    calls: u64,
    interrupt: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    last_generation: u64,
    exceeded: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

impl CallBudget {
    pub fn new(
        budget: u64,
        interrupt: Arc<AtomicBool>,
        generation: Arc<AtomicU64>,
        exceeded: Arc<AtomicBool>,
        cancelled: Arc<AtomicBool>,
    ) -> Self {
        let last_generation = generation.load(Ordering::Relaxed);
        Self {
            budget,
            calls: 0,
            interrupt,
            generation,
            last_generation,
            exceeded,
            cancelled,
        }
    }
}

impl<H: Heap> Profiler<H> for CallBudget {
    fn profile_call(
        &mut self,
        _memory: &Memory<H>,
        _call_code: Cons,
        _return: bool,
    ) -> Result<(), Error> {
        let generation = self.generation.load(Ordering::Relaxed);
        if generation != self.last_generation {
            self.calls = 0;
            self.last_generation = generation;
        }
        self.calls += 1;
        if self.interrupt.load(Ordering::Relaxed) {
            self.cancelled.store(true, Ordering::Relaxed);
            return Err(Error::IllegalInstruction);
        }
        if self.calls > self.budget {
            self.exceeded.store(true, Ordering::Relaxed);
            return Err(Error::IllegalInstruction);
        }
        Ok(())
    }

    fn profile_return(&mut self, _memory: &Memory<H>) -> Result<(), Error> {
        Ok(())
    }

    fn profile_event(&mut self, _name: &str) -> Result<(), Error> {
        Ok(())
    }
}
