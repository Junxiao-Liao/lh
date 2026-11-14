//! The channel-backed device: the VM's only IO boundary. Writes buffer and
//! flush when the VM next reads (the request/response protocol always reads
//! after writing); a closed input channel reads as EOF so the event loop exits.
//! The VM worker is a blocking thread, so reads use `blocking_recv`.

use std::collections::VecDeque;

use rust_i18n::t;
use stak_device::Device;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::extensions::strings::DEVICE_CLOSED;

pub struct ChannelDevice {
    input: UnboundedReceiver<Vec<u8>>,
    output: UnboundedSender<Vec<u8>>,
    error_output: UnboundedSender<Vec<u8>>,
    input_buffer: VecDeque<u8>,
    output_buffer: Vec<u8>,
    error_buffer: Vec<u8>,
}

impl ChannelDevice {
    pub fn new(
        input: UnboundedReceiver<Vec<u8>>,
        output: UnboundedSender<Vec<u8>>,
        error_output: UnboundedSender<Vec<u8>>,
    ) -> Self {
        Self {
            input,
            output,
            error_output,
            input_buffer: VecDeque::new(),
            output_buffer: Vec::new(),
            error_buffer: Vec::new(),
        }
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        if !self.output_buffer.is_empty() {
            let chunk = std::mem::take(&mut self.output_buffer);
            self.output.send(chunk).map_err(|_| DeviceError::Closed)?;
        }
        if !self.error_buffer.is_empty() {
            let chunk = std::mem::take(&mut self.error_buffer);
            self.error_output
                .send(chunk)
                .map_err(|_| DeviceError::Closed)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceError {
    Closed,
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => formatter.write_str(&t!(DEVICE_CLOSED)),
        }
    }
}

impl std::error::Error for DeviceError {}

impl Device for ChannelDevice {
    type Error = DeviceError;

    fn read(&mut self) -> Result<Option<u8>, Self::Error> {
        self.flush()?;
        while self.input_buffer.is_empty() {
            match self.input.blocking_recv() {
                Some(chunk) if !chunk.is_empty() => self.input_buffer.extend(chunk),
                Some(_) => continue,
                None => return Ok(None),
            }
        }
        Ok(self.input_buffer.pop_front())
    }

    fn write(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.output_buffer.push(byte);
        Ok(())
    }

    fn write_error(&mut self, byte: u8) -> Result<(), Self::Error> {
        self.error_buffer.push(byte);
        Ok(())
    }
}
