use lh_core::ResearchDepth;

use crate::{composer::Editor, selection::Selection};

use super::strings;

pub enum ResearchStage {
    SelectDepth {
        selection: Selection,
        depths: Vec<ResearchDepth>,
    },
    EnterQuestion {
        depth: ResearchDepth,
        editor: Editor,
    },
}

pub struct ResearchFlow {
    pub stage: ResearchStage,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResearchFlowOutcome {
    None,
    Launch {
        depth: ResearchDepth,
        question: String,
    },
    Close,
}

impl ResearchFlow {
    pub fn new() -> Self {
        let depths = ResearchDepth::ALL.to_vec();
        let labels: Vec<String> = depths.iter().copied().map(strings::depth_label).collect();
        let mut selection = Selection::new(labels);
        selection.move_down();
        Self {
            stage: ResearchStage::SelectDepth { selection, depths },
            message: None,
        }
    }

    pub fn move_up(&mut self) {
        if let ResearchStage::SelectDepth { selection, .. } = &mut self.stage {
            selection.move_up();
        }
    }

    pub fn move_down(&mut self) {
        if let ResearchStage::SelectDepth { selection, .. } = &mut self.stage {
            selection.move_down();
        }
    }

    pub fn input(&mut self, text: &str) {
        if let ResearchStage::EnterQuestion { editor, .. } = &mut self.stage {
            editor.insert(text);
        }
    }

    pub fn backspace(&mut self) {
        if let ResearchStage::EnterQuestion { editor, .. } = &mut self.stage {
            editor.backspace();
        }
    }

    pub fn confirm(&mut self) -> ResearchFlowOutcome {
        self.message = None;
        match &mut self.stage {
            ResearchStage::SelectDepth { selection, depths } => {
                let Some(index) = selection.selected_index() else {
                    return ResearchFlowOutcome::None;
                };
                let Some(&depth) = depths.get(index) else {
                    return ResearchFlowOutcome::None;
                };
                self.stage = ResearchStage::EnterQuestion {
                    depth,
                    editor: Editor::new(),
                };
                ResearchFlowOutcome::None
            }
            ResearchStage::EnterQuestion { depth, editor } => {
                let question = editor.text().trim().to_owned();
                if question.is_empty() {
                    self.message = Some(strings::empty_question());
                    return ResearchFlowOutcome::None;
                }
                ResearchFlowOutcome::Launch {
                    depth: *depth,
                    question,
                }
            }
        }
    }

    pub fn cancel(&mut self) -> ResearchFlowOutcome {
        ResearchFlowOutcome::Close
    }
}

impl Default for ResearchFlow {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectResearchArgs {
    OpenOverlay,
    Resume(String),
    Launch {
        depth: Option<ResearchDepth>,
        question: String,
    },
}

pub fn parse_direct_args(args: &str) -> DirectResearchArgs {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return DirectResearchArgs::OpenOverlay;
    }
    if let Some(rest) = trimmed.strip_prefix("resume ") {
        let run_id = rest.trim();
        if !run_id.is_empty() {
            return DirectResearchArgs::Resume(run_id.to_owned());
        }
    }
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace)
        && let Some(depth) = ResearchDepth::parse(first)
    {
        let question = rest.trim();
        if !question.is_empty() {
            return DirectResearchArgs::Launch {
                depth: Some(depth),
                question: question.to_owned(),
            };
        }
    }
    DirectResearchArgs::Launch {
        depth: None,
        question: trimmed.to_owned(),
    }
}
