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
    strings::{
        ALLOW_ONCE, ALLOW_PROJECT, ALLOW_SESSION, ALLOW_TRUST, DENY, HIDE_SCRIPT, SHOW_SCRIPT,
        TRUST, TRUST_NOTICE,
    },
};
use crate::theme::Theme;

pub struct ApprovalView {
    pub question: String,
    pub reason: String,
    pub remark: Option<String>,
    pub always: Option<String>,
    pub scroll: usize,
    details: ActionDetails,
    choices: Vec<(String, Choice)>,
    shows_script: bool,
    selected: usize,
    reply: ApprovalReply,
    rendered: RefCell<Option<RenderedDetails>>,
}

enum Choice {
    Answer(Answer),
    ShowScript,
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

fn choices(
    answers: impl Iterator<Item = (&'static str, Answer)>,
    details: &ActionDetails,
) -> Vec<(String, Choice)> {
    let script = matches!(details, ActionDetails::Workflow { .. })
        .then_some((SHOW_SCRIPT, Choice::ShowScript));
    answers
        .map(|(label, answer)| (label, Choice::Answer(answer)))
        .chain(script)
        .map(|(label, choice)| (t!(label).to_string(), choice))
        .collect()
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
        let answers = request
            .scopes
            .iter()
            .filter(|scope| always.is_some() || **scope == GrantScope::Once)
            .map(|scope| match scope {
                GrantScope::Once => (ALLOW_ONCE, Answer::Once),
                GrantScope::Session => (ALLOW_SESSION, Answer::Forever(StoredGrantScope::Session)),
                GrantScope::Project => (ALLOW_PROJECT, Answer::Forever(StoredGrantScope::Project)),
            })
            .chain([(DENY, Answer::Reject)]);
        let choices = choices(answers, &content.details);
        Self {
            question: content.question,
            reason: request.reason.clone(),
            remark: content.remark,
            always: always.map(|key| describe_always(key, workspace_root)),
            scroll: 0,
            details: content.details,
            choices,
            shows_script: false,
            selected: 0,
            reply: ApprovalReply::Action(reply),
            rendered: RefCell::new(None),
        }
    }

    pub fn for_trust(name: &str, details: ActionDetails, reply: oneshot::Sender<bool>) -> Self {
        let answers = [(ALLOW_TRUST, Answer::Once), (DENY, Answer::Reject)];
        Self {
            question: visible_line(&t!(TRUST, name = name)),
            reason: t!(TRUST_NOTICE).to_string(),
            remark: None,
            always: None,
            scroll: 0,
            choices: choices(answers.into_iter(), &details),
            details,
            shows_script: false,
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
        let answer = match self.choices.get(self.selected) {
            Some((_, Choice::Answer(answer))) => *answer,
            _ => Answer::Reject,
        };
        self.answer(answer);
    }

    pub fn show_or_hide_script(&mut self) -> bool {
        let Some((label, Choice::ShowScript)) = self.choices.get_mut(self.selected) else {
            return false;
        };
        self.shows_script = !self.shows_script;
        *label = t!(if self.shows_script {
            HIDE_SCRIPT
        } else {
            SHOW_SCRIPT
        })
        .into_owned();
        self.scroll = 0;
        self.rendered.replace(None);
        true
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
        let lines = Rc::new(render_details(
            &self.details,
            self.shows_script,
            width,
            theme,
        ));
        *self.rendered.borrow_mut() = Some(RenderedDetails {
            width,
            theme: theme.clone(),
            lines: Rc::clone(&lines),
        });
        lines
    }
}
