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
    pub scroll_offset: Option<usize>,
    pub web_tools_available: bool,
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
        Self::with_depth(None)
    }

    pub fn with_depth(preselected: Option<ResearchDepth>) -> Self {
        if let Some(depth) = preselected {
            return Self {
                stage: ResearchStage::EnterQuestion {
                    depth,
                    editor: Editor::new(),
                },
                message: None,
                scroll_offset: None,
                web_tools_available: true,
            };
        }
        Self {
            stage: select_depth_stage(),
            message: None,
            scroll_offset: None,
            web_tools_available: true,
        }
    }

    pub fn move_up(&mut self) {
        if let ResearchStage::SelectDepth { selection, .. } = &mut self.stage {
            selection.move_up();
            self.scroll_offset = None;
        }
    }

    pub fn move_down(&mut self) {
        if let ResearchStage::SelectDepth { selection, .. } = &mut self.stage {
            selection.move_down();
            self.scroll_offset = None;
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

    pub fn clear_input(&mut self) {
        if let Some(editor) = self.active_editor_mut() {
            editor.clear();
        }
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.stage {
            ResearchStage::EnterQuestion { editor, .. } => Some(editor),
            _ => None,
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
                self.scroll_offset = None;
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
        match &self.stage {
            ResearchStage::SelectDepth { .. } => ResearchFlowOutcome::Close,
            ResearchStage::EnterQuestion { .. } => {
                self.message = None;
                self.stage = select_depth_stage();
                self.scroll_offset = None;
                ResearchFlowOutcome::None
            }
        }
    }
}

fn select_depth_stage() -> ResearchStage {
    let depths = ResearchDepth::ALL.to_vec();
    let labels: Vec<String> = depths.iter().copied().map(strings::depth_label).collect();
    let mut selection = Selection::new(labels);
    selection.move_down();
    ResearchStage::SelectDepth { selection, depths }
}

impl Default for ResearchFlow {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectResearchArgs {
    OpenOverlay(Option<ResearchDepth>),
    MissingResumeId,
    Resume(String),
    Launch {
        depth: Option<ResearchDepth>,
        question: String,
    },
}

pub fn parse_direct_args(args: &str) -> DirectResearchArgs {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return DirectResearchArgs::OpenOverlay(None);
    }
    if trimmed.eq_ignore_ascii_case("resume") {
        return DirectResearchArgs::MissingResumeId;
    }
    if let Some(rest) = trimmed.strip_prefix("resume ") {
        let run_id = rest.trim();
        if run_id.is_empty() {
            return DirectResearchArgs::MissingResumeId;
        }
        return DirectResearchArgs::Resume(run_id.to_owned());
    }
    if let Some(depth) = ResearchDepth::parse(trimmed) {
        return DirectResearchArgs::OpenOverlay(Some(depth));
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
        return DirectResearchArgs::OpenOverlay(Some(depth));
    }
    DirectResearchArgs::Launch {
        depth: None,
        question: trimmed.to_owned(),
    }
}
