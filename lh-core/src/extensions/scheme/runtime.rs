//! The persistent extension VM: one worker thread runs the module's event loop
//! on a channel-backed device, and the host drives the asynchronous
//! request/response protocol per event. A shared generation counter resets the
//! call budget at each event; abort flags classify a worker unwind.

use std::{
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
};

use rust_i18n::t;
use stak_file::VoidFileSystem;
use stak_process_context::VoidProcessContext;
use stak_r7rs::SmallPrimitiveSet;
use stak_time::VoidClock;
use stak_vm::{Value, Vm};
use tokio::sync::{
    Mutex,
    mpsc::{self, UnboundedReceiver, UnboundedSender},
};

use crate::extensions::strings::{
    RUNTIME_BUDGET, RUNTIME_CANCELLED, RUNTIME_CRASHED, RUNTIME_DISABLED, RUNTIME_PROTOCOL,
};

use super::{
    call_budget::CallBudget,
    device::ChannelDevice,
    protocol::{HostMessage, MessageBuffer, VmMessage},
    sexpr::Sexpr,
};

pub const HANDLER_HEAP_SIZE: usize = 1 << 16;
pub const HANDLER_CALL_BUDGET: u64 = 1_000_000;

/// Performs a declared host effect for a VM request. The tool context supplies
/// an approval-backed handler; hook contexts supply one that fails closed.
#[async_trait::async_trait]
pub trait EffectHandler: Send {
    async fn handle(&mut self, primitive: &str, arguments: &Sexpr) -> Result<Sexpr, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    Disabled,
    Budget,
    Cancelled,
    Crashed,
    Protocol(String),
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Disabled => t!(RUNTIME_DISABLED).to_string(),
            Self::Budget => t!(RUNTIME_BUDGET).to_string(),
            Self::Cancelled => t!(RUNTIME_CANCELLED).to_string(),
            Self::Crashed => t!(RUNTIME_CRASHED).to_string(),
            Self::Protocol(detail) => t!(RUNTIME_PROTOCOL, detail = detail.as_str()).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for RuntimeError {}

pub struct ExtensionRuntime {
    input: StdMutex<Option<UnboundedSender<Vec<u8>>>>,
    inner: Mutex<Inner>,
    disabled: Arc<AtomicBool>,
    worker: StdMutex<Option<JoinHandle<()>>>,
    generation: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

struct Inner {
    output: UnboundedReceiver<Vec<u8>>,
    error_output: UnboundedReceiver<Vec<u8>>,
    decoder: MessageBuffer,
}

impl ExtensionRuntime {
    pub fn start(bytecode: Vec<u8>, interrupt: Arc<AtomicBool>) -> Self {
        let (input_sender, input_receiver) = mpsc::unbounded_channel();
        let (output_sender, output_receiver) = mpsc::unbounded_channel();
        let (error_sender, error_receiver) = mpsc::unbounded_channel();
        let device = ChannelDevice::new(input_receiver, output_sender, error_sender);
        let generation = Arc::new(AtomicU64::new(0));
        let exceeded = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));

        let worker = thread::spawn({
            let interrupt = Arc::clone(&interrupt);
            let generation = Arc::clone(&generation);
            let exceeded = Arc::clone(&exceeded);
            let cancelled = Arc::clone(&cancelled);
            move || {
                run_worker(bytecode, device, interrupt, generation, exceeded, cancelled);
            }
        });

        Self {
            input: StdMutex::new(Some(input_sender)),
            inner: Mutex::new(Inner {
                output: output_receiver,
                error_output: error_receiver,
                decoder: MessageBuffer::default(),
            }),
            disabled: Arc::new(AtomicBool::new(false)),
            worker: StdMutex::new(Some(worker)),
            generation,
            exceeded,
            cancelled,
        }
    }

    /// Drives one event to its result, performing declared effects through the
    /// handler. The inner lock serializes dispatch across callers.
    pub async fn dispatch(
        &self,
        event: &str,
        payload: Sexpr,
        effects: &mut dyn EffectHandler,
    ) -> Result<Sexpr, RuntimeError> {
        let mut inner = self.inner.lock().await;
        if self.disabled.load(Ordering::SeqCst) {
            return Err(RuntimeError::Disabled);
        }
        let input = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .ok_or(RuntimeError::Disabled)?;
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.exceeded.store(false, Ordering::SeqCst);
        self.cancelled.store(false, Ordering::SeqCst);
        input
            .send(
                HostMessage::Event {
                    event: event.to_owned(),
                    payload,
                }
                .encode(),
            )
            .map_err(|_| RuntimeError::Crashed)?;

        loop {
            while inner.error_output.try_recv().is_ok() {}
            let payload = loop {
                if let Some(message) = inner.decoder.next_message() {
                    break message;
                }
                match inner.output.recv().await {
                    Some(chunk) => inner.decoder.push(&chunk),
                    None => {
                        self.disabled.store(true, Ordering::SeqCst);
                        return Err(self.classify_abort());
                    }
                }
            };
            let payload = payload.map_err(|error| RuntimeError::Protocol(error.to_string()))?;
            match VmMessage::decode(&payload) {
                Ok(VmMessage::Request {
                    primitive,
                    arguments,
                }) => {
                    let response = effects.handle(&primitive, &arguments).await;
                    input
                        .send(HostMessage::Response(response).encode())
                        .map_err(|_| RuntimeError::Crashed)?;
                }
                Ok(VmMessage::Result(value)) => return Ok(value),
                Err(error) => return Err(RuntimeError::Protocol(error.to_string())),
            }
        }
    }

    fn classify_abort(&self) -> RuntimeError {
        if self.cancelled.load(Ordering::SeqCst) {
            RuntimeError::Cancelled
        } else if self.exceeded.load(Ordering::SeqCst) {
            RuntimeError::Budget
        } else {
            RuntimeError::Crashed
        }
    }

    /// Releases the VM: closes the input so the event loop reads EOF, then
    /// joins the worker. The caller dispatches `session_end` first.
    pub fn close(&self) {
        self.input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        self.disabled.store(true, Ordering::SeqCst);
        if let Some(worker) = self
            .worker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            let _ = worker.join();
        }
    }
}

impl Drop for ExtensionRuntime {
    fn drop(&mut self) {
        self.close();
    }
}

fn run_worker(
    bytecode: Vec<u8>,
    device: ChannelDevice,
    interrupt: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
) {
    let heap = vec![Value::default(); HANDLER_HEAP_SIZE];
    let mut profiler = CallBudget::new(
        HANDLER_CALL_BUDGET,
        interrupt,
        generation,
        exceeded,
        cancelled,
    );
    let vm = Vm::new(
        heap,
        SmallPrimitiveSet::new(
            device,
            VoidFileSystem::new(),
            VoidProcessContext::new(),
            VoidClock::new(),
        ),
    );
    if let Ok(vm) = vm {
        let mut vm = vm.with_profiler(&mut profiler);
        let _ = vm.run(bytecode.iter().copied());
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::extensions::scheme::compile::{compile, extension_source};

    struct RegisterEffects;

    #[async_trait::async_trait]
    impl EffectHandler for RegisterEffects {
        async fn handle(&mut self, primitive: &str, _arguments: &Sexpr) -> Result<Sexpr, String> {
            if primitive == "register" {
                Ok(Sexpr::symbol("ok"))
            } else {
                Err(format!("unexpected primitive {primitive}"))
            }
        }
    }

    #[tokio::test]
    async fn a_registered_tool_runs_and_returns_a_result() {
        let entry =
            "(register-tool \"echo\" \"echoes\" (list) (lambda (args) (list 'ok \"hello\")))";
        let bytecode = compile(&extension_source(entry), Arc::new(AtomicBool::new(false))).unwrap();
        let runtime = ExtensionRuntime::start(bytecode, Arc::new(AtomicBool::new(false)));

        let registered = runtime
            .dispatch("register", Sexpr::List(vec![]), &mut RegisterEffects)
            .await
            .unwrap();
        assert_eq!(registered, Sexpr::symbol("registered"));

        let payload = Sexpr::List(vec![
            Sexpr::List(vec![Sexpr::symbol("tool-name"), Sexpr::string("echo")]),
            Sexpr::List(vec![Sexpr::symbol("arguments"), Sexpr::List(vec![])]),
        ]);
        let result = runtime
            .dispatch("tool-call", payload, &mut RegisterEffects)
            .await
            .unwrap();
        assert_eq!(
            result,
            Sexpr::List(vec![Sexpr::symbol("ok"), Sexpr::string("hello")])
        );
        runtime.close();
    }
}
