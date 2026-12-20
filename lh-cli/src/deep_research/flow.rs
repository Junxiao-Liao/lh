use lh_core::DeepResearchDepth;

use crate::{composer::Editor, selection::Selection};

use super::strings;

pub enum DeepResearchStage {
    SelectDepth {
        selection: Selection,
        depths: Vec<DeepResearchDepth>,
    },
    EnterQuestion {
        depth: DeepResearchDepth,
        editor: Editor,
    },
}

pub struct DeepResearchFlow {
    pub stage: DeepResearchStage,
    pub message: Option<String>,
    pub scroll_offset: Option<usize>,
    pub web_tools_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepResearchFlowOutcome {
    None,
    Launch {
        depth: DeepResearchDepth,
        question: String,
    },
    Close,
}

impl DeepResearchFlow {
    pub fn new() -> Self {
        Self::with_depth(None)
    }

    pub fn with_depth(preselected: Option<DeepResearchDepth>) -> Self {
        if let Some(depth) = preselected {
            return Self {
                stage: DeepResearchStage::EnterQuestion {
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
        if let DeepResearchStage::SelectDepth { selection, .. } = &mut self.stage {
            selection.move_up();
            self.scroll_offset = None;
        }
    }

    pub fn move_down(&mut self) {
        if let DeepResearchStage::SelectDepth { selection, .. } = &mut self.stage {
            selection.move_down();
            self.scroll_offset = None;
        }
    }

    pub fn input(&mut self, text: &str) {
        if let DeepResearchStage::EnterQuestion { editor, .. } = &mut self.stage {
            editor.insert(text);
        }
    }

    pub fn backspace(&mut self) {
        if let DeepResearchStage::EnterQuestion { editor, .. } = &mut self.stage {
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
            DeepResearchStage::EnterQuestion { editor, .. } => Some(editor),
            _ => None,
        }
    }

    pub fn confirm(&mut self) -> DeepResearchFlowOutcome {
        self.message = None;
        match &mut self.stage {
            DeepResearchStage::SelectDepth { selection, depths } => {
                let Some(index) = selection.selected_index() else {
                    return DeepResearchFlowOutcome::None;
                };
                let Some(&depth) = depths.get(index) else {
                    return DeepResearchFlowOutcome::None;
                };
                self.stage = DeepResearchStage::EnterQuestion {
                    depth,
                    editor: Editor::new(),
                };
                self.scroll_offset = None;
                DeepResearchFlowOutcome::None
            }
            DeepResearchStage::EnterQuestion { depth, editor } => {
                let question = editor.text().trim().to_owned();
                if question.is_empty() {
                    self.message = Some(strings::empty_question());
                    return DeepResearchFlowOutcome::None;
                }
                DeepResearchFlowOutcome::Launch {
                    depth: *depth,
                    question,
                }
            }
        }
    }

    pub fn cancel(&mut self) -> DeepResearchFlowOutcome {
        match &self.stage {
            DeepResearchStage::SelectDepth { .. } => DeepResearchFlowOutcome::Close,
            DeepResearchStage::EnterQuestion { .. } => {
                self.message = None;
                self.stage = select_depth_stage();
                self.scroll_offset = None;
                DeepResearchFlowOutcome::None
            }
        }
    }
}

fn select_depth_stage() -> DeepResearchStage {
    let depths = DeepResearchDepth::ALL.to_vec();
    let labels: Vec<String> = depths.iter().copied().map(strings::depth_label).collect();
    let mut selection = Selection::new(labels);
    selection.move_down();
    DeepResearchStage::SelectDepth { selection, depths }
}

impl Default for DeepResearchFlow {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectDeepResearchArgs {
    OpenOverlay(Option<DeepResearchDepth>),
    MissingResumeId,
    Resume(String),
    Launch {
        depth: Option<DeepResearchDepth>,
        question: String,
    },
}

pub fn parse_direct_args(args: &str) -> DirectDeepResearchArgs {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return DirectDeepResearchArgs::OpenOverlay(None);
    }
    if trimmed.eq_ignore_ascii_case("resume") {
        return DirectDeepResearchArgs::MissingResumeId;
    }
    if let Some(rest) = trimmed.strip_prefix("resume ") {
        let run_id = rest.trim();
        if run_id.is_empty() {
            return DirectDeepResearchArgs::MissingResumeId;
        }
        return DirectDeepResearchArgs::Resume(run_id.to_owned());
    }
    if let Some(depth) = DeepResearchDepth::parse(trimmed) {
        return DirectDeepResearchArgs::OpenOverlay(Some(depth));
    }
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace)
        && let Some(depth) = DeepResearchDepth::parse(first)
    {
        let question = rest.trim();
        if !question.is_empty() {
            return DirectDeepResearchArgs::Launch {
                depth: Some(depth),
                question: question.to_owned(),
            };
        }
        return DirectDeepResearchArgs::OpenOverlay(Some(depth));
    }
    DirectDeepResearchArgs::Launch {
        depth: None,
        question: trimmed.to_owned(),
    }
}
