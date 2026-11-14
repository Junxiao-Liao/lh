//! Compiles extension source to bytecode by running the embedded Stak compiler
//! on a budgeted, heap-capped VM, so pathological source fails with a
//! diagnostic instead of hanging. The compiler bytecode is built from the
//! vendored compiler source at build time.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use rust_i18n::t;
use stak_device::ReadWriteDevice;
use stak_file::VoidFileSystem;
use stak_process_context::VoidProcessContext;
use stak_r7rs::{SmallError, SmallPrimitiveSet};
use stak_time::VoidClock;
use stak_vm::{Error as VmError, Value, Vm};

use crate::extensions::strings::{
    COMPILE_BUDGET, COMPILE_CANCELLED, COMPILE_HEAP, COMPILE_USER, COMPILE_VM,
};

use super::call_budget::CallBudget;

const COMPILER_BYTECODE: &[u8] = include_bytes!(env!("COMPILER_BYTECODE_FILE"));

const R7RS_PRELUDE: &str = include_str!("compiler/r7rs_prelude.scm");
pub const PRELUDE: &str = include_str!("prelude.scm");

pub const COMPILE_HEAP_SIZE: usize = 1 << 22;
pub const COMPILE_CALL_BUDGET: u64 = 50_000_000;

/// The full source compiled for an extension: the R7RS library prelude, the lh
/// protocol prelude, the entry, and the event-loop start. The cache key hashes
/// this whole source.
pub fn extension_source(entry: &str) -> String {
    format!("{R7RS_PRELUDE}\n{PRELUDE}\n{entry}\n(lh:run)\n")
}

/// A fingerprint of the embedded compiler bytecode, so a compiler upgrade
/// invalidates cached extension bytecode.
pub fn compiler_fingerprint() -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(COMPILER_BYTECODE);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    Budget,
    Cancelled,
    Heap,
    Vm(String),
    User(String),
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Budget => t!(COMPILE_BUDGET).to_string(),
            Self::Cancelled => t!(COMPILE_CANCELLED).to_string(),
            Self::Heap => t!(COMPILE_HEAP).to_string(),
            Self::Vm(detail) => t!(COMPILE_VM, detail = detail.as_str()).to_string(),
            Self::User(detail) => t!(COMPILE_USER, detail = detail.as_str()).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for CompileError {}

pub fn compile(source: &str, interrupt: Arc<AtomicBool>) -> Result<Vec<u8>, CompileError> {
    let mut output = Vec::new();
    let mut error_message = Vec::new();
    let device = ReadWriteDevice::new(source.as_bytes(), &mut output, &mut error_message);
    let heap = vec![Value::default(); COMPILE_HEAP_SIZE];
    let generation = Arc::new(AtomicU64::new(0));
    let exceeded = Arc::new(AtomicBool::new(false));
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut profiler = CallBudget::new(
        COMPILE_CALL_BUDGET,
        interrupt,
        generation,
        Arc::clone(&exceeded),
        Arc::clone(&cancelled),
    );
    let mut vm = Vm::new(
        heap,
        SmallPrimitiveSet::new(
            device,
            VoidFileSystem::new(),
            VoidProcessContext::new(),
            VoidClock::new(),
        ),
    )
    .map_err(|error| CompileError::Vm(error.to_string()))?
    .with_profiler(&mut profiler);

    let run = vm.run(COMPILER_BYTECODE.iter().copied());
    if cancelled.load(Ordering::SeqCst) {
        return Err(CompileError::Cancelled);
    }
    if exceeded.load(Ordering::SeqCst) {
        return Err(CompileError::Budget);
    }
    if !error_message.is_empty() {
        return Err(CompileError::User(
            String::from_utf8_lossy(&error_message).into_owned(),
        ));
    }
    match run {
        Ok(()) => Ok(output),
        Err(SmallError::Vm(VmError::OutOfMemory)) => Err(CompileError::Heap),
        Err(error) => Err(CompileError::Vm(error.to_string())),
    }
}
