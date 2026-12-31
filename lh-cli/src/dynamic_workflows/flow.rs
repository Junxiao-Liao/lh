use lh_core::api::dynamic_workflows::{
    DynamicWorkflowFile, DynamicWorkflowOrigin, DynamicWorkflowRunDetails, DynamicWorkflowRunId,
    DynamicWorkflowRunOverview, DynamicWorkflowRunState,
};

use super::{
    run_state::run_state_name,
    run_view::{RunAction, RunOutcome, RunView},
    save_form::SaveForm,
    strings,
};
use crate::{
    composer::Editor,
    keymap::Action,
    search_list::{SearchList, edit_text},
    terminal::Key,
    ui::{on_one_line, tr},
};

pub struct DynamicWorkflowArguments {
    pub file: DynamicWorkflowFile,
    pub editor: Editor,
}

pub enum DynamicWorkflowEntry<'a> {
    Run(&'a DynamicWorkflowRunOverview),
    Script(&'a DynamicWorkflowFile),
}

pub struct DynamicWorkflowFlow {
    pub files: Vec<DynamicWorkflowFile>,
    pub runs: Vec<DynamicWorkflowRunOverview>,
    pub list: SearchList,
    pub arguments: Option<DynamicWorkflowArguments>,
    pub run: Option<RunView>,
    opened_on_run: bool,
}

pub enum DynamicWorkflowOutcome {
    Stay,
    Launch {
        file: DynamicWorkflowFile,
        arguments: String,
    },
    OpenRun(DynamicWorkflowRunId),
    Act(RunAction),
    Close,
}

impl DynamicWorkflowFlow {
    pub fn new(files: Vec<DynamicWorkflowFile>, runs: Vec<DynamicWorkflowRunOverview>) -> Self {
        let list = SearchList::new(labels(&runs, &files));
        Self {
            files,
            runs,
            list,
            arguments: None,
            run: None,
            opened_on_run: false,
        }
    }

    pub fn on_run(details: DynamicWorkflowRunDetails) -> Self {
        Self {
            run: Some(RunView::new(details)),
            opened_on_run: true,
            ..Self::new(Vec::new(), Vec::new())
        }
    }

    pub fn entry(&self, index: usize) -> Option<DynamicWorkflowEntry<'_>> {
        match index.checked_sub(self.runs.len()) {
            None => self.runs.get(index).map(DynamicWorkflowEntry::Run),
            Some(index) => self.files.get(index).map(DynamicWorkflowEntry::Script),
        }
    }

    pub fn selected_entry(&self) -> Option<DynamicWorkflowEntry<'_>> {
        self.entry(self.list.selection.selected_index()?)
    }

    pub fn refresh_runs(&mut self, runs: Vec<DynamicWorkflowRunOverview>) {
        let selected = match self.selected_entry() {
            Some(DynamicWorkflowEntry::Run(selected)) => {
                runs.iter().position(|run| run.run_id == selected.run_id)
            }
            _ => self
                .list
                .selection
                .selected_index()
                .map(|index| index - self.runs.len() + runs.len()),
        };
        self.runs = runs;
        self.list
            .replace_labels(labels(&self.runs, &self.files), selected);
    }

    pub fn open_run(&mut self, details: DynamicWorkflowRunDetails) {
        self.run = Some(RunView::new(details));
    }

    pub fn shows_running_run(&self) -> bool {
        match &self.run {
            Some(run) => run.is_running(),
            None => self
                .runs
                .iter()
                .any(|run| run.state == DynamicWorkflowRunState::Running),
        }
    }

    pub fn handle_key(&mut self, key: Key, action: Option<Action>) -> DynamicWorkflowOutcome {
        if let Some(run) = &mut self.run {
            return match run.handle_key(key, action) {
                RunOutcome::Stay => DynamicWorkflowOutcome::Stay,
                RunOutcome::Act(action) => DynamicWorkflowOutcome::Act(action),
                RunOutcome::Back if self.opened_on_run => DynamicWorkflowOutcome::Close,
                RunOutcome::Back => {
                    self.run = None;
                    DynamicWorkflowOutcome::Stay
                }
            };
        }
        match (&mut self.arguments, key) {
            (None, Key::Esc) => DynamicWorkflowOutcome::Close,
            (None, Key::Enter) => self.open_selected(),
            (None, _) => {
                self.list.handle_key(key, action);
                DynamicWorkflowOutcome::Stay
            }
            (Some(_), Key::Esc) => {
                self.arguments = None;
                DynamicWorkflowOutcome::Stay
            }
            (Some(arguments), Key::Enter) => DynamicWorkflowOutcome::Launch {
                file: arguments.file.clone(),
                arguments: arguments.editor.text(),
            },
            (Some(arguments), _) => {
                edit_text(&mut arguments.editor, key, action);
                DynamicWorkflowOutcome::Stay
            }
        }
    }

    fn open_selected(&mut self) -> DynamicWorkflowOutcome {
        let file = match self.selected_entry() {
            None => return DynamicWorkflowOutcome::Stay,
            Some(DynamicWorkflowEntry::Run(run)) => {
                return DynamicWorkflowOutcome::OpenRun(run.run_id.clone());
            }
            Some(DynamicWorkflowEntry::Script(file)) => file.clone(),
        };
        self.arguments = Some(DynamicWorkflowArguments {
            file,
            editor: Editor::new(),
        });
        DynamicWorkflowOutcome::Stay
    }

    pub fn click(&mut self, position: usize) -> bool {
        match &mut self.run {
            Some(run) => run.click(position),
            None => self.list.click(position),
        }
    }

    pub fn set_scroll(&mut self, offset: usize) {
        match &mut self.run {
            Some(run) => run.scroll = Some(offset),
            None => self.list.scroll_offset = Some(offset),
        }
    }

    pub fn paste(&mut self, text: &str) {
        match (&mut self.run, &mut self.arguments) {
            (Some(run), _) => {
                if let Some(form) = &mut run.save_form {
                    form.editor_mut().insert(text);
                }
            }
            (None, Some(arguments)) => arguments.editor.insert(text),
            (None, None) => self.list.paste(text),
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match (&mut self.run, &mut self.arguments) {
            (Some(run), _) => run.save_form.as_mut().map(SaveForm::editor_mut),
            (None, Some(arguments)) => Some(&mut arguments.editor),
            (None, None) => Some(&mut self.list.search),
        }
    }
}

fn labels(runs: &[DynamicWorkflowRunOverview], files: &[DynamicWorkflowFile]) -> Vec<String> {
    let runs = runs
        .iter()
        .map(|run| format!("{} {}", on_one_line(&run.name), run_state_name(run.state)));
    let files = files
        .iter()
        .map(|file| format!("{} {}", file.name, origin_name(file.origin)));
    runs.chain(files).collect()
}

pub(super) fn origin_name(origin: DynamicWorkflowOrigin) -> String {
    tr(match origin {
        DynamicWorkflowOrigin::Project => strings::ORIGIN_PROJECT,
        DynamicWorkflowOrigin::User | DynamicWorkflowOrigin::Model => strings::ORIGIN_USER,
    })
}
