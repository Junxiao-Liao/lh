use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use axum::{extract::State, response::Response, routing::any};
use serde_json::Value;
use tokio::sync::watch;

use super::{
    responses::{gated_stream_reply, sse_chat_delta, sse_chat_finish, sse_chat_reasoning_delta},
    server::{MockLlmServer, MockTurnReply, ServerHandle, lock_mutex},
};

pub enum MockChatReply {
    Text(String),
    ToolCall {
        call_id: String,
        name: String,
        args: Value,
    },
}

pub struct MockChatServer {
    inner: MockLlmServer,
}

impl MockChatServer {
    pub fn start(replies: Vec<&str>) -> Self {
        Self::start_replies(
            replies
                .into_iter()
                .map(|reply| MockChatReply::Text(reply.to_owned()))
                .collect(),
        )
    }

    pub fn start_tool_then_text(call_id: &str, name: &str, args: Value, text: &str) -> Self {
        Self::start_replies(vec![
            MockChatReply::ToolCall {
                call_id: call_id.to_owned(),
                name: name.to_owned(),
                args,
            },
            MockChatReply::Text(text.to_owned()),
        ])
    }

    pub fn start_replies(replies: Vec<MockChatReply>) -> Self {
        let turns = replies
            .into_iter()
            .map(|reply| match reply {
                MockChatReply::Text(text) => MockTurnReply::Text { text, delay_ms: 0 },
                MockChatReply::ToolCall {
                    call_id,
                    name,
                    args,
                } => MockTurnReply::ToolCall {
                    call_id,
                    name,
                    args,
                },
            })
            .collect();
        Self {
            inner: MockLlmServer::start(turns, "ALLOW"),
        }
    }

    pub fn base_url(&self) -> String {
        self.inner.base_url()
    }

    pub fn recorded_requests(&self) -> Vec<String> {
        self.inner.recorded_requests()
    }
}

pub struct GatedStreamingChatServer {
    base_url: String,
    state: Arc<GatedState>,
    _server: ServerHandle,
}

struct GatedState {
    turn: AtomicUsize,
    release: watch::Sender<bool>,
    first_sse: String,
    second_sse: String,
    follow_up_reply: String,
}

#[derive(Debug)]
pub struct GateAlreadyReleased;

pub struct StreamGate {
    release: watch::Sender<bool>,
    released: Mutex<bool>,
}

impl StreamGate {
    pub fn send(&self, _: ()) -> Result<(), GateAlreadyReleased> {
        let mut released = lock_mutex(&self.released);
        if *released {
            return Err(GateAlreadyReleased);
        }
        *released = true;
        let _ = self.release.send(true);
        Ok(())
    }
}

impl GatedStreamingChatServer {
    pub fn start(
        first_chunk: String,
        second_chunk: String,
        follow_up_reply: String,
    ) -> (Self, StreamGate) {
        Self::start_sse(
            sse_chat_delta(&first_chunk),
            format!("{}{}", sse_chat_delta(&second_chunk), sse_chat_finish()),
            follow_up_reply,
        )
    }

    pub fn start_thinking(
        thinking: String,
        answer: String,
        follow_up_reply: String,
    ) -> (Self, StreamGate) {
        Self::start_sse(
            sse_chat_reasoning_delta(&thinking),
            format!("{}{}", sse_chat_delta(&answer), sse_chat_finish()),
            follow_up_reply,
        )
    }

    fn start_sse(
        first_sse: String,
        second_sse: String,
        follow_up_reply: String,
    ) -> (Self, StreamGate) {
        let (release, _) = watch::channel(false);
        let state = Arc::new(GatedState {
            turn: AtomicUsize::new(0),
            release: release.clone(),
            first_sse,
            second_sse,
            follow_up_reply,
        });
        let app = axum::Router::new()
            .fallback(any(gated_streaming_handler))
            .with_state(Arc::clone(&state));
        let server = ServerHandle::start(app);
        (
            Self {
                base_url: server.base_url.clone(),
                state,
                _server: server,
            },
            StreamGate {
                release,
                released: Mutex::new(false),
            },
        )
    }

    pub fn base_url(&self) -> String {
        self.base_url.clone()
    }
}

impl Drop for GatedStreamingChatServer {
    fn drop(&mut self) {
        let _ = self.state.release.send(true);
    }
}

async fn gated_streaming_handler(State(state): State<Arc<GatedState>>) -> Response {
    let turn_index = state.turn.fetch_add(1, Ordering::SeqCst);
    let gated = turn_index == 0;
    if gated {
        gated_stream_reply(
            state.first_sse.clone(),
            state.second_sse.clone(),
            state.release.clone(),
        )
    } else {
        let first = sse_chat_delta(&state.follow_up_reply);
        let (immediate, _) = watch::channel(true);
        gated_stream_reply(first, sse_chat_finish(), immediate)
    }
}
