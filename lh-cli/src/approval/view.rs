use std::{cell::RefCell, path::Path, rc::Rc};

use lh_core::api::tools::{Answer, GrantKey, GrantScope, StoredGrantScope};
use ratatui::text::Line;
use rust_i18n::t;
use tokio::sync::oneshot;

use super::{
    answerer::ApprovalRequest,
    content::{ActionDetails, describe_action, describe_always},
    hidden_characters::visible_line,
    render::{lines_left_out, render_details},
    strings::{ALLOW_ONCE, ALLOW_PROJECT, ALLOW_SESSION, ALLOW_TRUST, DENY, TRUST, TRUST_NOTICE},
};
use crate::theme::Theme;

pub struct ApprovalView {
    pub question: String,
    pub reason: String,
    pub remark: Option<String>,
    pub always: Option<String>,
    pub scroll: usize,
    details: ActionDetails,
    choices: Vec<(String, Answer)>,
    selected: usize,
    reply: ApprovalReply,
    rendered: RefCell<Option<RenderedDetails>>,
}

enum ApprovalReply {
    Action(oneshot::Sender<Answer>),
    Trust(oneshot::Sender<bool>),
}

struct RenderedDetails {
    width: usize,
    theme: Theme,
    lines: Rc<Vec<Line<'static>>>,
}

fn shows_what_is_remembered(key: &GrantKey, details: &ActionDetails) -> bool {
    !matches!(key, GrantKey::CommandText { .. }) || lines_left_out(details) == 0
}

impl ApprovalView {
    pub fn for_action(
        request: &ApprovalRequest,
        workspace_root: &Path,
        reply: oneshot::Sender<Answer>,
    ) -> Self {
        let content = describe_action(&request.action, workspace_root);
        let always = request
            .always
            .as_ref()
            .filter(|key| shows_what_is_remembered(key, &content.details));
        let choices = request
            .scopes
            .iter()
            .filter(|scope| always.is_some() || **scope == GrantScope::Once)
            .map(|scope| match scope {
                GrantScope::Once => (ALLOW_ONCE, Answer::Once),
                GrantScope::Session => (ALLOW_SESSION, Answer::Forever(StoredGrantScope::Session)),
                GrantScope::Project => (ALLOW_PROJECT, Answer::Forever(StoredGrantScope::Project)),
            })
            .chain([(DENY, Answer::Reject)])
            .map(|(label, answer)| (t!(label).to_string(), answer))
            .collect();
        Self {
            question: content.question,
            reason: request.reason.clone(),
            remark: content.remark,
            always: always.map(|key| describe_always(key, workspace_root)),
            scroll: 0,
            details: content.details,
            choices,
            selected: 0,
            reply: ApprovalReply::Action(reply),
            rendered: RefCell::new(None),
        }
    }

    pub fn for_trust(name: &str, summary: String, reply: oneshot::Sender<bool>) -> Self {
        Self {
            question: visible_line(&t!(TRUST, name = name)),
            reason: t!(TRUST_NOTICE).to_string(),
            remark: None,
            always: None,
            scroll: 0,
            details: ActionDetails::Text(summary),
            choices: vec![
                (t!(ALLOW_TRUST).to_string(), Answer::Once),
                (t!(DENY).to_string(), Answer::Reject),
            ],
            selected: 1,
            reply: ApprovalReply::Trust(reply),
            rendered: RefCell::new(None),
        }
    }

    pub fn choice_labels(&self) -> impl Iterator<Item = &str> {
        self.choices.iter().map(|(label, _)| label.as_str())
    }

    pub fn choice_count(&self) -> usize {
        self.choices.len()
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.choices.len().saturating_sub(1));
    }

    pub fn answer_selected(self) {
        let answer = self
            .choices
            .get(self.selected)
            .map_or(Answer::Reject, |(_, answer)| *answer);
        self.answer(answer);
    }

    pub fn deny(self) {
        self.answer(Answer::Reject);
    }

    fn answer(self, answer: Answer) {
        match self.reply {
            ApprovalReply::Action(reply) => {
                let _ = reply.send(answer);
            }
            ApprovalReply::Trust(reply) => {
                let _ = reply.send(answer != Answer::Reject);
            }
        }
    }

    pub fn is_withdrawn(&self) -> bool {
        match &self.reply {
            ApprovalReply::Action(reply) => reply.is_closed(),
            ApprovalReply::Trust(reply) => reply.is_closed(),
        }
    }

    pub fn lines_left_out(&self) -> usize {
        lines_left_out(&self.details)
    }

    pub fn detail_lines(&self, width: usize, theme: &Theme) -> Rc<Vec<Line<'static>>> {
        if let Some(rendered) = self.rendered.borrow().as_ref()
            && rendered.width == width
            && rendered.theme == *theme
        {
            return Rc::clone(&rendered.lines);
        }
        let lines = Rc::new(render_details(&self.details, width, theme));
        *self.rendered.borrow_mut() = Some(RenderedDetails {
            width,
            theme: theme.clone(),
            lines: Rc::clone(&lines),
        });
        lines
    }
}
