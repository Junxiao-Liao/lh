use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

use super::types::WireProtocol;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProtocolRow {
    #[column(variant = "chat-completions")]
    ChatCompletions,
    #[column(variant = "responses")]
    Responses,
    #[column(variant = "messages")]
    Messages,
    #[column(variant = "gemini")]
    Gemini,
}

impl ProtocolRow {
    pub(super) fn from_protocol(protocol: WireProtocol) -> Option<Self> {
        match protocol {
            WireProtocol::Auto => None,
            WireProtocol::ChatCompletions => Some(Self::ChatCompletions),
            WireProtocol::Responses => Some(Self::Responses),
            WireProtocol::Messages => Some(Self::Messages),
            WireProtocol::Gemini => Some(Self::Gemini),
        }
    }

    pub(super) fn to_protocol(self) -> WireProtocol {
        match self {
            Self::ChatCompletions => WireProtocol::ChatCompletions,
            Self::Responses => WireProtocol::Responses,
            Self::Messages => WireProtocol::Messages,
            Self::Gemini => WireProtocol::Gemini,
        }
    }
}

#[derive(Debug, Model)]
#[table = "model_protocol"]
pub(super) struct ModelProtocolRow {
    #[key]
    pub(super) model_ref: String,
    pub(super) protocol: ProtocolRow,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ModelProtocolRow::register(set);
}
