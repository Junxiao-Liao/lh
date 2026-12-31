use lh_core::api::session::{ChildSummary, TaskSummary};

use super::{can_cancel, can_resume};
use crate::{app::effect::Effect, dynamic_workflows::RunningWorkflow};

#[derive(Clone, Copy)]
pub enum DockItem<'a> {
    Workflow(&'a RunningWorkflow),
    Command(&'a TaskSummary),
    Subagent(&'a ChildSummary),
}

impl DockItem<'_> {
    pub fn can_stop(&self) -> bool {
        match self {
            Self::Workflow(_) => true,
            Self::Command(command) => command.state.is_active(),
            Self::Subagent(child) => can_cancel(child),
        }
    }

    pub fn can_resume(&self) -> bool {
        matches!(self, Self::Subagent(child) if can_resume(child))
    }

    pub fn open_effect(&self, session: &str) -> Effect {
        let session = session.to_owned();
        match self {
            Self::Workflow(run) => Effect::OpenDynamicWorkflowRun {
                session,
                run_id: run.summary.run_id.clone(),
            },
            Self::Command(command) => Effect::LoadTaskOutput {
                session,
                task_id: command.task_id.clone(),
            },
            Self::Subagent(child) => Effect::OpenChildSession {
                id: child.child_id.as_str().to_owned(),
            },
        }
    }

    pub fn stop_effect(&self, session: &str) -> Option<Effect> {
        let session = session.to_owned();
        self.can_stop().then(|| match self {
            Self::Workflow(run) => Effect::StopDynamicWorkflow {
                session,
                run_id: run.summary.run_id.clone(),
                agent: None,
            },
            Self::Command(command) => Effect::StopBackgroundCommand {
                session,
                task_id: command.task_id.clone(),
            },
            Self::Subagent(child) => Effect::CancelChild {
                session,
                child_id: child.child_id.clone(),
            },
        })
    }

    pub fn resume_effect(&self, session: &str) -> Option<Effect> {
        match self {
            Self::Subagent(child) if can_resume(child) => Some(Effect::ResumeChild {
                session: session.to_owned(),
                child_id: child.child_id.clone(),
            }),
            _ => None,
        }
    }
}
