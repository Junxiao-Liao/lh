use std::{collections::HashSet, time::Duration};

use lh_core::api::{
    dynamic_workflows::DynamicWorkflowAgentState,
    models::RequestPause,
    session::{TaskState, UserMessage},
    storage::TimestampMs,
};

use crate::{
    commands::Invocation,
    composer::{Editor, Menu},
    dynamic_workflows::RunningWorkflow,
    tasks::DockItem,
    transcript::{Transcript, delivered_input_block},
};

const SHORTEST_NOTICED_PAUSE: Duration = Duration::from_secs(2);

pub struct UndeliveredPrompt {
    pub text: String,
    pub ultracode: bool,
    pub is_in_transcript: bool,
}

pub struct SessionState {
    pub id: String,
    pub title: String,
    pub transcript: Transcript,
    pub composer: Editor,
    pub sent_command: Option<String>,
    pub menu: Option<Menu>,
    pub opening: bool,
    pub running_turn: bool,
    pub active_slash_runs: usize,
    pub undelivered_prompts: Vec<UndeliveredPrompt>,
    pub turn_started_ms: Option<i64>,
    pub next_try_ms: Option<i64>,
    pub last_pause_reason: Option<String>,
    pub model: String,
    pub read_only: bool,
    pub generation: GenerationStats,
    pub ctx_used: Option<u64>,
    pub ctx_window: Option<u64>,
    pub effort_levels: Vec<String>,
    pub last_cache_hit: Option<f64>,
    pub has_request: bool,
    pub tasks: Vec<lh_core::api::session::TaskSummary>,
    pub children: Vec<lh_core::api::session::ChildSummary>,
    pub running_workflows: Vec<RunningWorkflow>,
    pub workflow_agent_sessions: HashSet<String>,
    pub sandbox_summary: Option<String>,
    pub active_goal: Option<lh_core::api::session::Goal>,
}

fn is_command(text: &str, name: &str) -> bool {
    crate::commands::parse(text)
        .is_some_and(|invocation| crate::commands::full_name(&invocation.name) == name)
}

impl SessionState {
    pub fn new(id: &str, model: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: String::new(),
            transcript: Transcript::new(),
            composer: Editor::new(),
            sent_command: None,
            menu: None,
            opening: false,
            running_turn: false,
            active_slash_runs: 0,
            undelivered_prompts: Vec::new(),
            turn_started_ms: None,
            next_try_ms: None,
            last_pause_reason: None,
            model: model.to_owned(),
            read_only: false,
            generation: GenerationStats::default(),
            ctx_used: None,
            ctx_window: None,
            effort_levels: Vec::new(),
            last_cache_hit: None,
            has_request: false,
            tasks: Vec::new(),
            children: Vec::new(),
            running_workflows: Vec::new(),
            workflow_agent_sessions: HashSet::new(),
            sandbox_summary: None,
            active_goal: None,
        }
    }

    pub fn request_paused(&mut self, pause: RequestPause, now: TimestampMs) {
        let is_noticeable = pause.delay >= SHORTEST_NOTICED_PAUSE;
        self.next_try_ms = Some(now.0.saturating_add(pause.delay.as_millis() as i64));
        if is_noticeable && self.last_pause_reason.as_ref() != Some(&pause.reason) {
            self.transcript.push_message(pause.reason.clone());
            self.last_pause_reason = Some(pause.reason);
        }
    }

    pub fn seconds_until_next_try(&self, now: TimestampMs) -> Option<u64> {
        let remaining = self.next_try_ms?.saturating_sub(now.0);
        (remaining > 0).then(|| remaining.unsigned_abs().div_ceil(1000))
    }

    pub fn forget_pauses(&mut self) {
        self.next_try_ms = None;
        self.last_pause_reason = None;
    }

    pub fn turn_started(&mut self, now: TimestampMs) {
        self.running_turn = true;
        self.turn_started_ms = Some(now.0);
        self.forget_pauses();
    }

    pub fn send_prompt(&mut self, message: UserMessage) {
        let UserMessage { text, ultracode } = message;
        let is_in_transcript =
            !self.opening && !self.running_turn && self.undelivered_prompts.is_empty();
        if is_in_transcript {
            self.transcript.push_user(text.clone(), ultracode);
        }
        self.transcript.scroll_to_bottom();
        self.undelivered_prompts.push(UndeliveredPrompt {
            text,
            ultracode,
            is_in_transcript,
        });
    }

    pub fn prompt_delivered(&mut self, text: String) {
        let pending = self.take_undelivered(&text);
        let is_in_transcript = pending
            .as_ref()
            .is_some_and(|prompt| prompt.is_in_transcript);
        let ultracode = pending.is_some_and(|prompt| prompt.ultracode);
        if !is_in_transcript {
            self.transcript.push(delivered_input_block(text, ultracode));
        }
    }

    pub fn take_back_prompts(&mut self, texts: &[String]) {
        let draft_dismissed = self.composer.keyword_is_dismissed();
        let draft_started_ultracode = crate::ultracode::starts_ultracode(&self.composer, true);
        let mut restored_ultracode = false;
        for text in texts.iter().rev() {
            let Some(prompt) = self.take_undelivered(text) else {
                continue;
            };
            restored_ultracode |= prompt.ultracode;
            if prompt.is_in_transcript {
                self.transcript.pop_last_user_if(text);
            }
        }
        if self.transcript.is_empty() {
            self.title.clear();
        }
        let draft = Some(self.composer.text()).filter(|draft| !draft.trim().is_empty());
        let restored: Vec<String> = texts.iter().cloned().chain(draft).collect();
        self.composer.set_text(&restored.join("\n\n"));
        let keep_dismissed = !restored_ultracode && (draft_dismissed || !draft_started_ultracode);
        if keep_dismissed {
            crate::ultracode::dismiss_word(&mut self.composer);
        }
    }

    pub fn give_back_command(&mut self, name: &str) {
        self.return_command_if(name, |invocation| {
            !invocation.args.trim().is_empty() || crate::commands::find(&invocation.name).is_none()
        });
    }

    pub fn keep_command_in_field(&mut self, name: &str) {
        self.return_command_if(name, |_| true);
    }

    fn return_command_if(&mut self, name: &str, is_returned: impl Fn(&Invocation) -> bool) {
        let command = self
            .sent_command
            .take_if(|command| is_command(command, name));
        if let Some(command) = command
            && self.composer.is_empty()
            && crate::commands::parse(&command).is_some_and(|invocation| is_returned(&invocation))
        {
            self.composer.set_text(&command);
        }
    }

    pub fn dock_items(&self) -> Vec<DockItem<'_>> {
        let workflows = self.running_workflows.iter().map(DockItem::Workflow);
        let commands = self.tasks.iter().map(DockItem::Command);
        let children = self.children.iter().map(DockItem::Subagent);
        workflows.chain(commands).chain(children).collect()
    }

    pub fn dock_item(&self, index: usize) -> Option<DockItem<'_>> {
        self.dock_items().get(index).copied()
    }

    pub fn has_running_child(&self, id: &str) -> bool {
        let subagent = self
            .children
            .iter()
            .any(|child| child.child_id.as_str() == id && child.state == TaskState::Running);
        subagent
            || self
                .running_workflows
                .iter()
                .flat_map(RunningWorkflow::agents)
                .any(|agent| {
                    agent.state == DynamicWorkflowAgentState::Running
                        && agent
                            .child_session_id
                            .as_ref()
                            .is_some_and(|child| child.as_str() == id)
                })
    }

    pub fn is_working(&self) -> bool {
        self.running_turn || self.active_slash_runs > 0 || !self.undelivered_prompts.is_empty()
    }

    pub fn waiting_prompts(&self) -> impl Iterator<Item = &str> {
        self.undelivered_prompts
            .iter()
            .filter(|prompt| !prompt.is_in_transcript)
            .map(|prompt| prompt.text.as_str())
    }

    fn take_undelivered(&mut self, text: &str) -> Option<UndeliveredPrompt> {
        let index = self
            .undelivered_prompts
            .iter()
            .position(|prompt| prompt.text == text)?;
        Some(self.undelivered_prompts.remove(index))
    }

    pub fn record_request_usage(
        &mut self,
        usage: Option<lh_core::api::models::Usage>,
        duration_ms: u64,
    ) {
        self.has_request = true;
        if let Some(usage) = usage {
            self.generation.record(usage.output, duration_ms);
            let total_input = usage.total_input();
            self.ctx_used = Some(total_input.saturating_add(usage.output));
            self.last_cache_hit =
                (total_input > 0).then_some(usage.cache_read as f64 / total_input as f64);
        } else {
            self.last_cache_hit = None;
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GenerationStats {
    pub total_output: u64,
    pub total_duration_ms: u64,
}

impl GenerationStats {
    pub fn rate(&self) -> Option<f64> {
        if self.total_duration_ms == 0 || self.total_output == 0 {
            None
        } else {
            Some(self.total_output as f64 / (self.total_duration_ms as f64 / 1000.0))
        }
    }

    pub fn record(&mut self, output: u64, duration_ms: u64) {
        self.total_output += output;
        self.total_duration_ms += duration_ms;
    }

    pub fn from_totals(totals: lh_core::api::session::UsageTotals) -> Self {
        Self {
            total_output: totals.total_output(),
            total_duration_ms: totals.turn.generation_ms
                + totals.side.generation_ms
                + totals.summary.generation_ms
                + totals.child.generation_ms
                + totals.deep_research.generation_ms,
        }
    }
}
