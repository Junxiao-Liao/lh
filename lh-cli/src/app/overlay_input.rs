use lh_core::{Answer, ApprovalMode, WriteScope};
use rust_i18n::t;

use super::{
    effect::Effect,
    state::*,
    update::{enter_auto_mode, start_study, write_mode},
};
use crate::{
    composer::Editor,
    config::{ConfigEdit, ConfigOutcome, ConfigPageId, ConfigRoute},
    keymap::Action,
    login::{LoginContinuation, LoginFlow, LoginOutcome},
    models::{EffortSlider, ModelPicker, ModelPickerTarget, PickerContinuation},
    modes::{StudyChoice, StudyPhase},
    onboarding::OnboardingStep,
    terminal::{Key, MouseAction},
};

pub fn handle_overlay_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
    let single_line = cleaned.replace('\n', " ");
    match &mut state.overlay {
        Some(Overlay::Login(flow)) => flow.input(&cleaned.replace('\n', "")),
        Some(Overlay::Config(surface)) => {
            if surface.edit.is_some() {
                surface.edit_input(&single_line);
            } else {
                surface.filter_input(&single_line);
            }
        }
        Some(Overlay::ModelPicker(picker)) => {
            picker.search_editor.insert(&single_line);
            picker.sync_filter();
        }
        Some(Overlay::SessionPicker(picker)) => {
            picker.search_editor.insert(&single_line);
            picker.sync_filter();
        }
        Some(Overlay::EffortPicker(picker)) => {
            picker.slider.input_text(&single_line);
        }
        Some(Overlay::Tree { selection, .. }) => {
            let mut filter = selection.filter().to_owned();
            filter.push_str(&single_line);
            selection.set_filter(&filter);
        }
        Some(Overlay::Plan(editor)) => editor.edit_input(&single_line),
        Some(Overlay::Subtask(flow)) => flow.input(&single_line),
        Some(Overlay::Workflow(flow)) => flow.input(&single_line),
        Some(Overlay::Research(flow)) => flow.input(&single_line),
        _ => {}
    }
    Vec::new()
}

pub fn handle_overlay_mouse(state: &mut AppState, action: MouseAction) -> Vec<Effect> {
    let step = 3usize;
    match (&mut state.overlay, action) {
        (Some(Overlay::Help { scroll }), MouseAction::ScrollUp)
        | (Some(Overlay::Diff { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Context { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::TaskOutput { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Approval { scroll, .. }), MouseAction::ScrollUp)
        | (Some(Overlay::Trust { scroll, .. }), MouseAction::ScrollUp) => {
            *scroll = scroll.saturating_sub(step);
        }
        (Some(Overlay::Help { scroll }), MouseAction::ScrollDown)
        | (Some(Overlay::Diff { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Context { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::TaskOutput { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Approval { scroll, .. }), MouseAction::ScrollDown)
        | (Some(Overlay::Trust { scroll, .. }), MouseAction::ScrollDown) => {
            *scroll = scroll.saturating_add(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollUp) => {
            overlay.scroll = overlay.scroll.saturating_sub(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollDown) => {
            overlay.scroll = overlay.scroll.saturating_add(step);
        }
        (Some(Overlay::ModelPicker(picker)), MouseAction::ScrollUp) => picker.move_up(),
        (Some(Overlay::ModelPicker(picker)), MouseAction::ScrollDown) => picker.move_down(),
        (Some(Overlay::SessionPicker(picker)), MouseAction::ScrollUp) => picker.move_up(),
        (Some(Overlay::SessionPicker(picker)), MouseAction::ScrollDown) => picker.move_down(),
        (Some(Overlay::Config(surface)), MouseAction::ScrollUp) => surface.move_up(),
        (Some(Overlay::Config(surface)), MouseAction::ScrollDown) => surface.move_down(),
        (Some(Overlay::Tree { selection, .. }), MouseAction::ScrollUp) => selection.move_up(),
        (Some(Overlay::Tree { selection, .. }), MouseAction::ScrollDown) => selection.move_down(),
        _ => {}
    }
    Vec::new()
}

pub fn active_overlay_editor_mut(overlay: &mut Overlay) -> Option<&mut Editor> {
    match overlay {
        Overlay::Config(surface) => surface.active_editor_mut(),
        Overlay::Login(flow) => flow.active_editor_mut(),
        Overlay::ModelPicker(picker) => Some(&mut picker.search_editor),
        Overlay::SessionPicker(picker) => Some(&mut picker.search_editor),
        Overlay::EffortPicker(picker) => Some(&mut picker.slider.editor),
        Overlay::Plan(editor) => editor.active_editor_mut(),
        Overlay::Subtask(flow) => flow.active_editor_mut(),
        Overlay::Workflow(flow) => flow.active_editor_mut(),
        Overlay::Research(flow) => flow.active_editor_mut(),
        _ => None,
    }
}

pub fn active_overlay_slider_mut(overlay: &mut Overlay) -> Option<&mut EffortSlider> {
    match overlay {
        Overlay::EffortPicker(picker) => Some(&mut picker.slider),
        Overlay::Config(surface) => surface.active_slider_mut(),
        _ => None,
    }
}

pub fn handle_overlay(state: &mut AppState, key: Key) -> Vec<Effect> {
    let action = state.keymap.resolve(key);
    let is_interrupt = matches!(action, Some(Action::Interrupt));

    match state.overlay.take() {
        Some(Overlay::Approval {
            mut view,
            answer,
            mut scroll,
        }) => {
            if is_interrupt || matches!(key, Key::Esc) {
                let _ = answer.send(Answer::Reject);
                return Vec::new();
            }
            match key {
                Key::Up => view.selection.move_up(),
                Key::Down => view.selection.move_down(),
                Key::PageUp => scroll = scroll.saturating_sub(6),
                Key::PageDown => scroll = scroll.saturating_add(6),
                Key::Enter => {
                    let _ = answer.send(view.answer());
                    return Vec::new();
                }
                Key::Char(ch) => {
                    if let Some(quick) = view.quick_answer(ch) {
                        let _ = answer.send(quick);
                        return Vec::new();
                    }
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Approval {
                view,
                answer,
                scroll,
            });
            Vec::new()
        }
        Some(Overlay::Trust {
            name,
            summary,
            answer,
            mut selection,
            mut scroll,
        }) => {
            if is_interrupt || matches!(key, Key::Esc) {
                let _ = answer.send(false);
                return Vec::new();
            }
            match key {
                Key::Up => selection.move_up(),
                Key::Down => selection.move_down(),
                Key::PageUp => scroll = scroll.saturating_sub(6),
                Key::PageDown => scroll = scroll.saturating_add(6),
                Key::Enter => {
                    let _ = answer.send(selection.selected_index() == Some(0));
                    return Vec::new();
                }
                Key::Char('n') | Key::Char('N') => {
                    let _ = answer.send(false);
                    return Vec::new();
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Trust {
                name,
                summary,
                answer,
                selection,
                scroll,
            });
            Vec::new()
        }
        Some(Overlay::Help { mut scroll }) => {
            if is_interrupt
                || matches!(key, Key::Esc | Key::Enter)
                || matches!(action, Some(Action::ToggleHelp))
            {
                return Vec::new();
            }
            match key {
                Key::Up => scroll = scroll.saturating_sub(1),
                Key::Down => scroll = scroll.saturating_add(1),
                Key::PageUp => scroll = scroll.saturating_sub(10),
                Key::PageDown => scroll = scroll.saturating_add(10),
                Key::Home => scroll = 0,
                _ => {}
            }
            state.overlay = Some(Overlay::Help { scroll });
            Vec::new()
        }
        Some(Overlay::Diff { diff, mut scroll }) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return Vec::new();
            }
            match (key, action) {
                (Key::PageUp, _) | (_, Some(Action::PageUp)) => scroll = scroll.saturating_sub(10),
                (Key::PageDown, _) | (_, Some(Action::PageDown)) => {
                    scroll = scroll.saturating_add(10);
                }
                (Key::Home, _) => scroll = 0,
                (Key::Up, _) | (_, Some(Action::ScrollUp)) | (_, Some(Action::CursorUp)) => {
                    scroll = scroll.saturating_sub(1);
                }
                (Key::Down, _) | (_, Some(Action::ScrollDown)) | (_, Some(Action::CursorDown)) => {
                    scroll = scroll.saturating_add(1);
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Diff { diff, scroll });
            Vec::new()
        }
        Some(Overlay::Context { report, mut scroll }) => {
            if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
                return Vec::new();
            }
            match key {
                Key::Up => scroll = scroll.saturating_sub(1),
                Key::Down => scroll = scroll.saturating_add(1),
                Key::PageUp => scroll = scroll.saturating_sub(10),
                Key::PageDown => scroll = scroll.saturating_add(10),
                Key::Home => scroll = 0,
                _ => {}
            }
            state.overlay = Some(Overlay::Context { report, scroll });
            Vec::new()
        }
        Some(Overlay::TaskOutput {
            task_id,
            output,
            mut scroll,
        }) => {
            if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
                return Vec::new();
            }
            match key {
                Key::Up => scroll = scroll.saturating_sub(1),
                Key::Down => scroll = scroll.saturating_add(1),
                Key::PageUp => scroll = scroll.saturating_sub(10),
                Key::PageDown => scroll = scroll.saturating_add(10),
                Key::Home => scroll = 0,
                _ => {}
            }
            state.overlay = Some(Overlay::TaskOutput {
                task_id,
                output,
                scroll,
            });
            Vec::new()
        }
        Some(Overlay::Btw(mut overlay)) => {
            if is_interrupt || matches!(key, Key::Esc | Key::Enter) {
                overlay.close();
                return Vec::new();
            }
            match key {
                Key::Up => overlay.scroll_up(),
                Key::Down => overlay.scroll_down(),
                Key::PageUp => overlay.scroll = overlay.scroll.saturating_sub(10),
                Key::PageDown => overlay.scroll = overlay.scroll.saturating_add(10),
                Key::Home => overlay.scroll = 0,
                _ => {}
            }
            state.overlay = Some(Overlay::Btw(overlay));
            Vec::new()
        }
        Some(Overlay::SessionPicker(mut picker)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return Vec::new();
            }
            if handle_inline_editor_key(&mut picker.search_editor, key, action) {
                picker.sync_filter();
                state.overlay = Some(Overlay::SessionPicker(picker));
                return Vec::new();
            }
            match key {
                Key::Up => picker.move_up(),
                Key::Down => picker.move_down(),
                Key::PageUp => picker.move_page_up(),
                Key::PageDown => picker.move_page_down(),
                Key::Enter => {
                    if let Some(listing) = picker.selected() {
                        let id = listing.id.as_str().to_owned();
                        return vec![Effect::OpenSession { id }];
                    }
                    return Vec::new();
                }
                Key::Char(character) => {
                    picker.search_editor.insert_char(character);
                    picker.sync_filter();
                }
                Key::Backspace => {
                    picker.search_editor.backspace();
                    picker.sync_filter();
                }
                Key::Ctrl('u') => picker.set_filter(""),
                _ => {}
            }
            state.overlay = Some(Overlay::SessionPicker(picker));
            Vec::new()
        }
        Some(Overlay::ModelPicker(mut picker)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return finish_picker_continuation(state, picker.target.continuation(), false, None);
            }
            if matches!(key, Key::Ctrl('k'))
                && matches!(picker.target, ModelPickerTarget::AutoModeReviewer)
            {
                let next_after_auto =
                    crate::modes::next(ApprovalMode::Auto, cfg!(feature = "bundled"));
                return vec![write_mode(state, next_after_auto)];
            }
            if handle_inline_editor_key(&mut picker.search_editor, key, action) {
                picker.sync_filter();
                state.overlay = Some(Overlay::ModelPicker(picker));
                return Vec::new();
            }
            match key {
                Key::Tab | Key::Ctrl('s') => picker.toggle_scope(),
                Key::Up => picker.move_up(),
                Key::Down => picker.move_down(),
                Key::PageUp => picker.move_page_up(),
                Key::PageDown => picker.move_page_down(),
                Key::Enter => {
                    if let Some(reference) = picker.selected_reference() {
                        let scope = picker.scope;
                        return match picker.target {
                            ModelPickerTarget::SessionModel { continuation } => {
                                let session = state.tabs.active_id().unwrap_or("").to_owned();
                                vec![
                                    Effect::SetModel {
                                        session,
                                        reference: reference.clone(),
                                        scope,
                                    },
                                    Effect::OpenEffortPicker {
                                        key: "thinking".to_owned(),
                                        model_override: Some(reference),
                                        scope,
                                        continuation,
                                    },
                                ]
                            }
                            ModelPickerTarget::ConfigKey {
                                key,
                                continuation,
                                ..
                            } => {
                                if key == "model" {
                                    let session =
                                        state.tabs.active_id().unwrap_or("").to_owned();
                                    vec![
                                        Effect::SetModel {
                                            session,
                                            reference: reference.clone(),
                                            scope,
                                        },
                                        Effect::OpenEffortPicker {
                                            key: "thinking".to_owned(),
                                            model_override: Some(reference),
                                            scope,
                                            continuation,
                                        },
                                    ]
                                } else if key == "approval.reviewer.model" {
                                    state.reviewer_model_configured = true;
                                    vec![
                                        Effect::WriteSetting {
                                            key,
                                            value: reference.clone(),
                                            scope,
                                        },
                                        Effect::OpenEffortPicker {
                                            key: "approval.reviewer.effort".to_owned(),
                                            model_override: Some(reference),
                                            scope,
                                            continuation,
                                        },
                                    ]
                                } else {
                                    let msg = t!(
                                        "config.saved",
                                        key = key.as_str(),
                                        scope = scope.as_str()
                                    )
                                    .to_string();
                                    let mut effects = vec![Effect::WriteSetting {
                                        key,
                                        value: reference,
                                        scope,
                                    }];
                                    effects.extend(finish_picker_continuation(
                                        state,
                                        continuation,
                                        true,
                                        Some(msg),
                                    ));
                                    effects
                                }
                            }
                            ModelPickerTarget::AutoModeReviewer => {
                                state.reviewer_model_configured = true;
                                vec![
                                    Effect::WriteSetting {
                                        key: "approval.reviewer.model".to_owned(),
                                        value: reference.clone(),
                                        scope,
                                    },
                                    Effect::OpenEffortPicker {
                                        key: "approval.reviewer.effort".to_owned(),
                                        model_override: Some(reference),
                                        scope,
                                        continuation: PickerContinuation::EnterAutoMode,
                                    },
                                ]
                            }
                        };
                    }
                }
                Key::Char(character) => {
                    picker.search_editor.insert_char(character);
                    picker.sync_filter();
                }
                Key::Backspace => {
                    picker.search_editor.backspace();
                    picker.sync_filter();
                }
                Key::Ctrl('u') => picker.set_filter(""),
                _ => {}
            }
            state.overlay = Some(Overlay::ModelPicker(picker));
            Vec::new()
        }
        Some(Overlay::EffortPicker(mut picker)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return finish_picker_continuation(state, picker.continuation, true, None);
            }
            match key {
                Key::Tab | Key::Ctrl('s') => picker.toggle_scope(),
                Key::Left => picker.slider.step_left(false),
                Key::Right => picker.slider.step_right(false),
                Key::Up | Key::CtrlRight | Key::AltRight => picker.slider.step_right(true),
                Key::Down | Key::CtrlLeft | Key::AltLeft => picker.slider.step_left(true),
                Key::Home => picker.slider.set_min(),
                Key::End => picker.slider.set_max(),
                Key::Backspace => picker.slider.backspace(),
                Key::Char(ch) if ch.is_ascii_digit() || ch == '.' => {
                    picker.slider.input_text(&ch.to_string());
                }
                Key::Enter => {
                    let (label, value) = picker.selected_value();
                    let scope = picker.scope;
                    let msg = if picker.key == "approval.reviewer.effort" {
                        format!("reviewer reasoning effort: {label} ({value})")
                    } else {
                        t!(
                            "models.effort_set",
                            label = label.as_str(),
                            value = value.as_str()
                        )
                        .to_string()
                    };
                    state.set_toast(msg.clone(), ToastKind::Success);
                    let mut effects = vec![Effect::WriteSetting {
                        key: picker.key,
                        value,
                        scope,
                    }];
                    effects.extend(finish_picker_continuation(
                        state,
                        picker.continuation,
                        true,
                        Some(msg),
                    ));
                    return effects;
                }
                _ => {}
            }
            state.overlay = Some(Overlay::EffortPicker(picker));
            Vec::new()
        }
        Some(Overlay::Tree {
            entries,
            mut selection,
        }) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return Vec::new();
            }
            match key {
                Key::Up => selection.move_up(),
                Key::Down => selection.move_down(),
                Key::PageUp => selection.move_page_up(8),
                Key::PageDown => selection.move_page_down(8),
                Key::Char(character) => {
                    let mut filter = selection.filter().to_owned();
                    filter.push(character);
                    selection.set_filter(&filter);
                }
                Key::Backspace => {
                    let mut filter = selection.filter().to_owned();
                    filter.pop();
                    selection.set_filter(&filter);
                }
                Key::Ctrl('u') => selection.set_filter(""),
                Key::Enter => {
                    if let Some(index) = selection.selected_index() {
                        let ordinal = entries[index].ordinal;
                        let session = state.tabs.active_id().unwrap_or("").to_owned();
                        return vec![Effect::Rewind { session, ordinal }];
                    }
                    return Vec::new();
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Tree { entries, selection });
            Vec::new()
        }
        Some(Overlay::StudyOffer(mut offer)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                state.study = StudyPhase::Idle;
                return Vec::new();
            }
            match key {
                Key::Up => offer.selection.move_up(),
                Key::Down => offer.selection.move_down(),
                Key::Enter => {
                    let choice = offer.choice();
                    let session = offer.session.clone();
                    return match choice {
                        StudyChoice::Learn => start_study(state, session),
                        StudyChoice::NotNow => {
                            state.study = StudyPhase::Idle;
                            vec![write_mode(state, ApprovalMode::Auto)]
                        }
                        StudyChoice::Never => {
                            state.study = StudyPhase::Idle;
                            vec![
                                Effect::DismissAutoStudy,
                                write_mode(state, ApprovalMode::Auto),
                            ]
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::StudyOffer(offer));
            Vec::new()
        }
        Some(Overlay::Subtask(mut flow)) => {
            if is_interrupt {
                return Vec::new();
            }
            if matches!(key, Key::Esc) {
                if matches!(flow.cancel(), crate::subtask::SubtaskOutcome::Close) {
                    return Vec::new();
                }
                state.overlay = Some(Overlay::Subtask(flow));
                return Vec::new();
            }
            if let Some(editor) = flow.active_editor_mut()
                && handle_inline_editor_key(editor, key, action)
            {
                state.overlay = Some(Overlay::Subtask(flow));
                return Vec::new();
            }
            match key {
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Char(character) => flow.input(&character.to_string()),
                Key::Enter => {
                    return match flow.confirm() {
                        crate::subtask::SubtaskOutcome::Launch {
                            backend,
                            agent,
                            task,
                        } => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            vec![Effect::RunSubtask {
                                session,
                                backend,
                                agent,
                                task,
                            }]
                        }
                        crate::subtask::SubtaskOutcome::Close => Vec::new(),
                        crate::subtask::SubtaskOutcome::None => {
                            state.overlay = Some(Overlay::Subtask(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Subtask(flow));
            Vec::new()
        }
        Some(Overlay::Workflow(mut flow)) => {
            if is_interrupt {
                return Vec::new();
            }
            if matches!(key, Key::Esc) {
                if matches!(flow.cancel(), crate::workflows::WorkflowOutcome::Close) {
                    return Vec::new();
                }
                state.overlay = Some(Overlay::Workflow(flow));
                return Vec::new();
            }
            if let Some(editor) = flow.active_editor_mut()
                && handle_inline_editor_key(editor, key, action)
            {
                state.overlay = Some(Overlay::Workflow(flow));
                return Vec::new();
            }
            match key {
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Char(character) => flow.input(&character.to_string()),
                Key::Enter => {
                    return match flow.confirm() {
                        crate::workflows::WorkflowOutcome::Launch { file, arguments } => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            vec![Effect::RunWorkflow {
                                session,
                                name: file.name,
                                path: file.path,
                                origin: file.origin,
                                arguments,
                            }]
                        }
                        crate::workflows::WorkflowOutcome::Close => Vec::new(),
                        crate::workflows::WorkflowOutcome::None => {
                            state.overlay = Some(Overlay::Workflow(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Workflow(flow));
            Vec::new()
        }
        Some(Overlay::Research(mut flow)) => {
            if is_interrupt {
                return Vec::new();
            }
            if matches!(key, Key::Esc) {
                if matches!(
                    flow.cancel(),
                    crate::research::ResearchFlowOutcome::Close
                ) {
                    return Vec::new();
                }
                state.overlay = Some(Overlay::Research(flow));
                return Vec::new();
            }
            if let Some(editor) = flow.active_editor_mut()
                && handle_inline_editor_key(editor, key, action)
            {
                state.overlay = Some(Overlay::Research(flow));
                return Vec::new();
            }
            match key {
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Char(character) => flow.input(&character.to_string()),
                Key::Enter => {
                    return match flow.confirm() {
                        crate::research::ResearchFlowOutcome::Launch { depth, question } => {
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            let context_brief = state
                                .active_session()
                                .and_then(|s| s.transcript.last_assistant_text())
                                .map(str::to_owned);
                            vec![Effect::RunResearch {
                                session,
                                launch: Box::new(lh_core::ResearchLaunch {
                                    resume: None,
                                    question: Some(question),
                                    depth: Some(depth),
                                    context_brief,
                                    parent_session_id: None,
                                    parallel: None,
                                    token_budget: None,
                                    search_tools: None,
                                    fetch_tools: None,
                                }),
                            }]
                        }
                        crate::research::ResearchFlowOutcome::Close => Vec::new(),
                        crate::research::ResearchFlowOutcome::None => {
                            state.overlay = Some(Overlay::Research(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Research(flow));
            Vec::new()
        }
        Some(Overlay::Config(surface)) => {
            if is_interrupt {
                return Vec::new();
            }
            handle_config(state, *surface, key, action)
        }
        Some(Overlay::Login(flow)) => {
            if is_interrupt {
                if let LoginContinuation::ReturnToOnboarding = flow.continuation
                    && let Some(mut onboarding) = state.pending_onboarding.take()
                {
                    onboarding.return_without_advancing();
                    state.overlay = Some(Overlay::Onboarding(onboarding));
                }
                return Vec::new();
            }
            handle_login(state, flow, key, action)
        }
        Some(Overlay::Onboarding(flow)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                state.pending_onboarding = None;
                return Vec::new();
            }
            handle_onboarding(state, flow, key)
        }
        Some(Overlay::Plan(editor)) => {
            if is_interrupt {
                return Vec::new();
            }
            handle_plan(state, *editor, key, action)
        }
        None => Vec::new(),
    }
}

fn handle_plan(
    state: &mut AppState,
    mut editor: crate::plans::PlanEditor,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if editor.edit.is_some() {
        if matches!(key, Key::Esc) {
            editor.cancel();
            state.overlay = Some(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        if matches!(key, Key::Enter) {
            let outcome = editor.confirm_edit();
            return finish_plan(state, editor, outcome);
        }
        if let Some(inline) = editor.active_editor_mut()
            && handle_inline_editor_key(inline, key, action)
        {
            state.overlay = Some(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        match key {
            Key::Backspace => editor.edit_backspace(),
            Key::Char(character) => editor.edit_input(&character.to_string()),
            _ => {}
        }
        state.overlay = Some(Overlay::Plan(Box::new(editor)));
        return Vec::new();
    }
    let outcome = match key {
        Key::Esc => editor.cancel(),
        Key::Up => {
            editor.move_up();
            crate::plans::PlanOutcome::None
        }
        Key::Down => {
            editor.move_down();
            crate::plans::PlanOutcome::None
        }
        Key::Enter => {
            editor.start_edit();
            crate::plans::PlanOutcome::None
        }
        Key::Char(' ') => editor.cycle_status(),
        Key::Char('p') => editor.cycle_priority(),
        Key::Char('a') => editor.add_entry(),
        Key::Char('d') => editor.remove_entry(),
        _ => crate::plans::PlanOutcome::None,
    };
    finish_plan(state, editor, outcome)
}

fn finish_plan(
    state: &mut AppState,
    editor: crate::plans::PlanEditor,
    outcome: crate::plans::PlanOutcome,
) -> Vec<Effect> {
    match outcome {
        crate::plans::PlanOutcome::Write(entries) => {
            let session = state.tabs.active_id().unwrap_or("").to_owned();
            state.overlay = Some(Overlay::Plan(Box::new(editor)));
            vec![Effect::WritePlan { session, entries }]
        }
        crate::plans::PlanOutcome::Close => Vec::new(),
        crate::plans::PlanOutcome::None => {
            state.overlay = Some(Overlay::Plan(Box::new(editor)));
            Vec::new()
        }
    }
}

fn handle_config(
    state: &mut AppState,
    mut surface: crate::config::ConfigSurface,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if surface.edit.is_some() {
        if matches!(key, Key::Esc) {
            surface.cancel();
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            return Vec::new();
        }
        if matches!(key, Key::Ctrl('s')) {
            surface.toggle_scope();
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            return Vec::new();
        }
        if matches!(key, Key::Enter) {
            let outcome = surface.confirm_edit();
            return finish_config(state, surface, outcome);
        }
        if let Some(ConfigEdit::Effort { slider, .. }) = &mut surface.edit {
            match key {
                Key::Left => slider.step_left(false),
                Key::Right => slider.step_right(false),
                Key::Up | Key::CtrlRight | Key::AltRight => slider.step_right(true),
                Key::Down | Key::CtrlLeft | Key::AltLeft => slider.step_left(true),
                Key::Home => slider.set_min(),
                Key::End => slider.set_max(),
                Key::Backspace => slider.backspace(),
                Key::Char(ch) if ch.is_ascii_digit() || ch == '.' => {
                    slider.input_text(&ch.to_string());
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            return Vec::new();
        }
        if let Some(editor) = surface.active_editor_mut()
            && handle_inline_editor_key(editor, key, action)
        {
            surface.sync_filter();
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            return Vec::new();
        }
        match key {
            Key::Up => surface.move_up(),
            Key::Down => surface.move_down(),
            Key::PageUp => surface.move_page_up(),
            Key::PageDown => surface.move_page_down(),
            Key::Backspace => surface.edit_backspace(),
            Key::Char(character) => surface.edit_input(&character.to_string()),
            _ => {}
        }
        state.overlay = Some(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }

    if let Some(editor) = surface.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        surface.sync_filter();
        state.overlay = Some(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }

    match key {
        Key::Esc => {
            let outcome = surface.cancel();
            return finish_config(state, surface, outcome);
        }
        Key::Ctrl('s') => surface.toggle_scope(),
        Key::Ctrl('r') => {
            let outcome = surface.reset_selected();
            return finish_config(state, surface, outcome);
        }
        Key::Up => surface.move_up(),
        Key::Down => surface.move_down(),
        Key::PageUp => surface.move_page_up(),
        Key::PageDown => surface.move_page_down(),
        Key::Backspace => surface.filter_backspace(),
        Key::Ctrl('u') => surface.clear_filter(),
        Key::Char(character) => surface.filter_input(&character.to_string()),
        Key::Enter => {
            let outcome = surface.activate_selected();
            return finish_config(state, surface, outcome);
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Config(Box::new(surface)));
    Vec::new()
}

fn finish_config(
    state: &mut AppState,
    mut surface: crate::config::ConfigSurface,
    outcome: ConfigOutcome,
) -> Vec<Effect> {
    match outcome {
        ConfigOutcome::Write { key, value, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::WriteConfig { key, value, scope }]
        }
        ConfigOutcome::WriteMany { entries, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::WriteConfigMany { entries, scope }]
        }
        ConfigOutcome::Reset { key, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfig { key, scope }]
        }
        ConfigOutcome::ResetMany { keys, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfigMany { keys, scope }]
        }
        ConfigOutcome::Revoke(entry) => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::RevokeGrant(entry)]
        }
        ConfigOutcome::OpenModelPicker { key, label, scope } => {
            let current = surface
                .snapshot
                .keys
                .iter()
                .find(|row| row.name == key)
                .map(|row| row.value.clone())
                .filter(|val| !val.is_empty());
            let provider_names: Vec<String> =
                state.providers.iter().map(|p| p.id.clone()).collect();
            let target = ModelPickerTarget::ConfigKey {
                key,
                label,
                continuation: PickerContinuation::ReturnToConfig {
                    route: surface.route,
                    scope: surface.target_scope,
                    onboarding_entry_page: surface.onboarding_entry_page,
                },
            };
            state.overlay = Some(Overlay::ModelPicker(ModelPicker::loading(
                target.clone(),
                current,
                provider_names,
                scope,
            )));
            vec![Effect::LoadModels {
                target,
                provider_filter: None,
                scope,
            }]
        }
        ConfigOutcome::WriteAndOpenModelPicker {
            key,
            value,
            scope,
            model_key,
            model_label,
        } => {
            let current = surface
                .snapshot
                .keys
                .iter()
                .find(|row| row.name == model_key)
                .map(|row| row.value.clone())
                .filter(|val| !val.is_empty());
            let provider_names: Vec<String> =
                state.providers.iter().map(|p| p.id.clone()).collect();
            let target = ModelPickerTarget::ConfigKey {
                key: model_key,
                label: model_label,
                continuation: PickerContinuation::ReturnToConfig {
                    route: surface.route,
                    scope: surface.target_scope,
                    onboarding_entry_page: surface.onboarding_entry_page,
                },
            };
            state.overlay = Some(Overlay::ModelPicker(ModelPicker::loading(
                target.clone(),
                current,
                provider_names,
                scope,
            )));
            vec![
                Effect::WriteSetting { key, value, scope },
                Effect::LoadModels {
                    target,
                    provider_filter: None,
                    scope,
                },
            ]
        }
        ConfigOutcome::OpenLogin => {
            state.overlay = Some(Overlay::Login(LoginFlow::with_continuation(
                state.providers.clone(),
                false,
                LoginContinuation::ReturnToConfig {
                    route: surface.route,
                    scope: surface.target_scope,
                    onboarding_entry_page: surface.onboarding_entry_page,
                },
            )));
            Vec::new()
        }
        ConfigOutcome::Close => {
            if surface.onboarding_entry_page.is_some()
                && let Some(mut onboarding) = state.pending_onboarding.take()
            {
                onboarding.complete_current_and_advance();
                state.overlay = Some(Overlay::Onboarding(onboarding));
            }
            Vec::new()
        }
        ConfigOutcome::None => {
            surface.message = None;
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            Vec::new()
        }
    }
}

fn handle_login(
    state: &mut AppState,
    mut flow: LoginFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if matches!(key, Key::Esc) {
        if matches!(flow.cancel(), LoginOutcome::Close) {
            return cancel_login_continuation(state, flow.continuation);
        }
        state.overlay = Some(Overlay::Login(flow));
        return Vec::new();
    }
    if let Some(editor) = flow.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        flow.sync_filter();
        state.overlay = Some(Overlay::Login(flow));
        return Vec::new();
    }
    match key {
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            let outcome = flow.confirm();
            return match outcome {
                LoginOutcome::StoreKey { provider_id, key } => {
                    state.overlay = Some(Overlay::Login(flow));
                    vec![Effect::StoreApiKey {
                        provider: provider_id,
                        key,
                    }]
                }
                LoginOutcome::Remove {
                    provider_id,
                    method,
                } => {
                    state.overlay = Some(Overlay::Login(flow));
                    vec![Effect::RemoveCredential {
                        provider: provider_id,
                        method,
                    }]
                }
                LoginOutcome::BeginSubscription {
                    provider_id,
                    method,
                } => {
                    state.overlay = Some(Overlay::Login(flow));
                    vec![Effect::BeginSubscription {
                        provider: provider_id,
                        method,
                    }]
                }
                LoginOutcome::CreateCustomProvider(spec) => {
                    state.overlay = Some(Overlay::Login(flow));
                    vec![Effect::CreateCustomProvider(spec)]
                }
                LoginOutcome::Close => cancel_login_continuation(state, flow.continuation),
                LoginOutcome::None => {
                    state.overlay = Some(Overlay::Login(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.overlay = Some(Overlay::Login(flow));
    Vec::new()
}

fn handle_onboarding(
    state: &mut AppState,
    mut flow: crate::onboarding::OnboardingFlow,
    key: Key,
) -> Vec<Effect> {
    match key {
        Key::Tab | Key::Char('s') => {
            if flow.skip_or_next() {
                state.pending_onboarding = None;
                return Vec::new();
            }
            state.overlay = Some(Overlay::Onboarding(flow));
            Vec::new()
        }
        Key::Backspace | Key::Left => {
            flow.back();
            state.overlay = Some(Overlay::Onboarding(flow));
            Vec::new()
        }
        Key::Enter => {
            if flow.current == OnboardingStep::Extensions && flow.finished_last_step {
                state.pending_onboarding = None;
                return Vec::new();
            }
            let step = flow.current;
            state.pending_onboarding = Some(flow);
            match step {
                OnboardingStep::Provider => {
                    state.overlay = Some(Overlay::Login(LoginFlow::with_continuation(
                        state.providers.clone(),
                        false,
                        LoginContinuation::ReturnToOnboarding,
                    )));
                    Vec::new()
                }
                OnboardingStep::Model => {
                    let active_model = state
                        .active_session()
                        .map(|session| session.model.clone())
                        .filter(|model| model != "no model" && !model.is_empty());
                    let provider_names: Vec<String> =
                        state.providers.iter().map(|p| p.id.clone()).collect();
                    let target = ModelPickerTarget::SessionModel {
                        continuation: PickerContinuation::ReturnToOnboarding,
                    };
                    state.overlay = Some(Overlay::ModelPicker(ModelPicker::loading(
                        target.clone(),
                        active_model,
                        provider_names,
                        WriteScope::Project,
                    )));
                    vec![Effect::LoadModels {
                        target,
                        provider_filter: None,
                        scope: WriteScope::Project,
                    }]
                }
                OnboardingStep::Permissions => {
                    onboarding_config_effect(ConfigPageId::Approvals)
                }
                OnboardingStep::Editing => onboarding_config_effect(ConfigPageId::Editing),
                OnboardingStep::Subagents => onboarding_config_effect(ConfigPageId::Subagents),
                OnboardingStep::Extensions => onboarding_config_effect(ConfigPageId::Extensions),
            }
        }
        _ => {
            state.overlay = Some(Overlay::Onboarding(flow));
            Vec::new()
        }
    }
}

fn onboarding_config_effect(page: ConfigPageId) -> Vec<Effect> {
    vec![Effect::LoadConfig(Some(ConfigOpenTarget {
        route: ConfigRoute::Page(page),
        scope: WriteScope::Project,
        onboarding_entry_page: Some(page),
        status_message: None,
    }))]
}

fn cancel_login_continuation(
    state: &mut AppState,
    continuation: LoginContinuation,
) -> Vec<Effect> {
    match continuation {
        LoginContinuation::Close => Vec::new(),
        LoginContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message: None,
        }))],
        LoginContinuation::ReturnToOnboarding => {
            if let Some(mut onboarding) = state.pending_onboarding.take() {
                onboarding.return_without_advancing();
                state.overlay = Some(Overlay::Onboarding(onboarding));
            }
            Vec::new()
        }
    }
}

fn finish_picker_continuation(
    state: &mut AppState,
    continuation: PickerContinuation,
    advance_onboarding: bool,
    status_message: Option<String>,
) -> Vec<Effect> {
    match continuation {
        PickerContinuation::Close => Vec::new(),
        PickerContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message,
        }))],
        PickerContinuation::ReturnToOnboarding => {
            if let Some(mut onboarding) = state.pending_onboarding.take() {
                if advance_onboarding {
                    onboarding.complete_current_and_advance();
                } else {
                    onboarding.return_without_advancing();
                }
                state.overlay = Some(Overlay::Onboarding(onboarding));
            }
            Vec::new()
        }
        PickerContinuation::EnterAutoMode => {
            if let Some(session) = state.tabs.active_id().map(str::to_owned) {
                enter_auto_mode(state, session)
            } else {
                Vec::new()
            }
        }
    }
}

fn handle_inline_editor_key(editor: &mut Editor, key: Key, action: Option<Action>) -> bool {
    match (key, action) {
        (Key::Left, _) | (_, Some(Action::CursorLeft)) => editor.move_left(),
        (Key::Right, _) | (_, Some(Action::CursorRight)) => editor.move_right(),
        (Key::Home, _) | (_, Some(Action::CursorHome)) => editor.move_home(),
        (Key::End, _) | (_, Some(Action::CursorEnd)) => editor.move_end(),
        (Key::Delete, _) | (_, Some(Action::DeleteForward)) => editor.delete_forward(),
        (_, Some(Action::CursorWordLeft)) => editor.move_word_left(),
        (_, Some(Action::CursorWordRight)) => editor.move_word_right(),
        (_, Some(Action::DeleteWordBackward)) => editor.delete_word_backward(),
        (_, Some(Action::DeleteWordForward)) => editor.delete_word_forward(),
        (_, Some(Action::KillLineBackward)) => editor.kill_to_start(),
        (_, Some(Action::KillLineForward)) => editor.kill_to_end(),
        _ => return false,
    }
    true
}
