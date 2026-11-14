//! The host/VM message vocabulary. Messages are whitespace-delimited
//! S-expressions: the VM reads and writes them with native Scheme ports, and
//! the host reassembles them from the byte stream with a prefix parser. The
//! synchronous request/response exchange needs no message ids.

use super::sexpr::{self, Sexpr, SexprError};

#[derive(Clone, Debug, PartialEq)]
pub enum HostMessage {
    Event { event: String, payload: Sexpr },
    Response(Result<Sexpr, String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum VmMessage {
    Request { primitive: String, arguments: Sexpr },
    Result(Sexpr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    Sexpr(SexprError),
    Malformed(String),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sexpr(error) => write!(formatter, "{error}"),
            Self::Malformed(detail) => write!(formatter, "malformed protocol message: {detail}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

impl From<SexprError> for ProtocolError {
    fn from(error: SexprError) -> Self {
        Self::Sexpr(error)
    }
}

impl HostMessage {
    pub fn encode(&self) -> Vec<u8> {
        let envelope = match self {
            Self::Event { event, payload } => Sexpr::List(vec![
                Sexpr::symbol("event"),
                Sexpr::symbol(event),
                payload.clone(),
            ]),
            Self::Response(Ok(value)) => Sexpr::List(vec![
                Sexpr::symbol("response"),
                Sexpr::symbol("ok"),
                value.clone(),
            ]),
            Self::Response(Err(message)) => Sexpr::List(vec![
                Sexpr::symbol("response"),
                Sexpr::symbol("error"),
                Sexpr::string(message),
            ]),
        };
        let mut bytes = envelope.render().into_bytes();
        bytes.push(b'\n');
        bytes
    }
}

impl VmMessage {
    pub fn decode(payload: &str) -> Result<Self, ProtocolError> {
        let value = sexpr::parse(payload)?;
        let items = value
            .as_list()
            .ok_or_else(|| ProtocolError::Malformed("expected a list".into()))?;
        let tag = items
            .first()
            .and_then(Sexpr::as_symbol)
            .ok_or_else(|| ProtocolError::Malformed("missing message tag".into()))?;
        match tag {
            "request" => {
                let primitive = items.get(1).and_then(Sexpr::as_symbol).ok_or_else(|| {
                    ProtocolError::Malformed("request needs a primitive name".into())
                })?;
                let arguments = items
                    .get(2)
                    .cloned()
                    .ok_or_else(|| ProtocolError::Malformed("request needs arguments".into()))?;
                Ok(Self::Request {
                    primitive: primitive.to_owned(),
                    arguments,
                })
            }
            "result" => {
                let value = items
                    .get(1)
                    .cloned()
                    .ok_or_else(|| ProtocolError::Malformed("result needs a value".into()))?;
                Ok(Self::Result(value))
            }
            other => Err(ProtocolError::Malformed(format!(
                "unknown VM message tag {other}"
            ))),
        }
    }
}

/// Reassembles whitespace-delimited S-expression messages from a byte stream.
#[derive(Default)]
pub struct MessageBuffer {
    buffer: Vec<u8>,
}

impl MessageBuffer {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    pub fn next_message(&mut self) -> Option<Result<String, ProtocolError>> {
        let text = match std::str::from_utf8(&self.buffer) {
            Ok(text) => text,
            Err(_) => return None,
        };
        match sexpr::parse_prefix(text) {
            Ok((_, consumed)) => {
                let payload = text[..consumed].to_owned();
                self.buffer.drain(..consumed);
                Some(Ok(payload))
            }
            Err(SexprError::UnexpectedEnd) => None,
            Err(error) => {
                self.buffer.clear();
                Some(Err(ProtocolError::Sexpr(error)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn buffer_of(bytes: &[u8]) -> MessageBuffer {
        let mut buffer = MessageBuffer::default();
        buffer.push(bytes);
        buffer
    }

    #[test]
    fn a_request_round_trips_through_the_stream() {
        let message = VmMessage::Request {
            primitive: "exec".into(),
            arguments: Sexpr::List(vec![Sexpr::string("ls -la")]),
        };
        let envelope = Sexpr::List(vec![
            Sexpr::symbol("request"),
            Sexpr::symbol("exec"),
            Sexpr::List(vec![Sexpr::string("ls -la")]),
        ]);
        let mut bytes = envelope.render().into_bytes();
        bytes.push(b'\n');
        let mut buffer = buffer_of(&bytes);
        let payload = buffer.next_message().unwrap().unwrap();
        assert_eq!(VmMessage::decode(&payload).unwrap(), message);
        assert!(buffer.next_message().is_none());
    }

    #[test]
    fn a_message_split_across_pushes_reassembles() {
        let bytes = b"(result (ok \"done\"))\n";
        let mut buffer = MessageBuffer::default();
        buffer.push(&bytes[..3]);
        assert!(buffer.next_message().is_none());
        buffer.push(&bytes[3..]);
        let payload = buffer.next_message().unwrap().unwrap();
        assert_eq!(
            VmMessage::decode(&payload).unwrap(),
            VmMessage::Result(Sexpr::List(vec![
                Sexpr::symbol("ok"),
                Sexpr::string("done")
            ]))
        );
    }

    #[test]
    fn two_messages_in_one_chunk_separate() {
        let mut buffer = buffer_of(b"(result (ok \"a\")) (result (ok \"b\"))");
        assert_eq!(
            VmMessage::decode(&buffer.next_message().unwrap().unwrap()).unwrap(),
            VmMessage::Result(Sexpr::List(vec![Sexpr::symbol("ok"), Sexpr::string("a")]))
        );
        assert_eq!(
            VmMessage::decode(&buffer.next_message().unwrap().unwrap()).unwrap(),
            VmMessage::Result(Sexpr::List(vec![Sexpr::symbol("ok"), Sexpr::string("b")]))
        );
    }

    #[test]
    fn host_messages_render_their_envelopes() {
        let event = HostMessage::Event {
            event: "session_start".into(),
            payload: Sexpr::List(vec![]),
        };
        let bytes = event.encode();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains("(event session_start ())"));
    }
}
