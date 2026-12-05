use lh_core::{Answer, ApprovalMode, WriteScope};

pub(crate) use super::overlay_onboarding::maybe_load_onboarding_step_models;
pub use super::overlay_pointer::{
    clamp_overlay_primary_scroll, handle_overlay_click, handle_overlay_mouse,
    set_overlay_list_scroll, set_overlay_primary_scroll,
};
use super::{
    effect::Effect,
    overlay_config::{
        cancel_login_continuation, handle_config, handle_extension_setup, handle_login,
    },
    overlay_onboarding::handle_onboarding,
    state::{AppState, ConfigOpenTarget, Overlay, ToastKind},
    update::{enter_auto_mode, start_study, write_mode},
};
use crate::{
    composer::Editor,
    keymap::Action,
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelSlot, PickerContinuation, format_effort,
        handle_model_effort_key, handle_model_effort_paste,
    },
    modes::{StudyChoice, StudyPhase},
    onboarding::{OnboardingStep, SetupFocus},
    terminal::Key,
    tree::RewindAction,
    ui::{is_approval_commit_key, is_approval_in_grace},
};

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub fn finish_approval(state: &mut AppState) {
    if let Some((view, answer)) = state.pending_approvals.pop_front() {
        let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
        state.push_overlay(Overlay::Approval {
            view,
            answer,
            scroll: 0,
            opened_at_ms,
        });
    }
}

pub fn handle_overlay_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
    let single_line = cleaned.replace('\n', " ");
    match state.active_overlay_mut() {
        Some(Overlay::Login(flow)) => flow.input(&cleaned.replace('\n', "")),
        Some(Overlay::ExtensionSetup(flow)) => flow.handle_paste(&cleaned),
        Some(Overlay::Config(surface)) => {
            if surface.edit.is_some() {
                surface.edit_input(&single_line);
            }
        }
        Some(Overlay::ModelEffort(picker)) => handle_model_effort_paste(picker, text),
        Some(Overlay::Onboarding(flow)) => {
            if flow.current == OnboardingStep::Model
                && matches!(flow.focus, SetupFocus::Content)
                && let Some(picker) = &mut flow.model_picker
            {
                handle_model_effort_paste(picker, text);
            }
        }
        Some(Overlay::SessionPicker(picker)) => {
            picker.search_editor.insert(&single_line);
            picker.sync_filter();
        }
        Some(Overlay::Tree(tree)) => {
            if !tree.search_active {
                tree.start_search();
            }
            tree.search_editor.insert(&single_line);
            tree.sync_search();
        }
        Some(Overlay::Plan(editor)) => editor.edit_input(&single_line),
        Some(Overlay::Subtask(flow)) => flow.input(&single_line),
        Some(Overlay::Workflow(flow)) => flow.input(&single_line),
        Some(Overlay::Research(flow)) => flow.input(&single_line),
        _ => {}
    }
    Vec::new()
}

pub fn active_overlay_editor_mut(overlay: &mut Overlay) -> Option<&mut Editor> {
    match overlay {
        Overlay::Config(surface) => surface.active_editor_mut(),
        Overlay::Login(flow) => flow.active_editor_mut(),
        Overlay::ModelEffort(picker) => {
            if picker.numeric_mode {
                Some(&mut picker.effort_editor)
            } else {
                Some(&mut picker.search_editor)
            }
        }
        Overlay::Onboarding(flow) => {
            if flow.current == OnboardingStep::Model && matches!(flow.focus, SetupFocus::Content) {
                flow.model_picker.as_mut().map(|picker| {
                    if picker.numeric_mode {
                        &mut picker.effort_editor
                    } else {
                        &mut picker.search_editor
                    }
                })
            } else {
                None
            }
        }
        Overlay::SessionPicker(picker) => Some(&mut picker.search_editor),
        Overlay::Tree(tree) => tree.search_active.then_some(&mut tree.search_editor),
        Overlay::Plan(editor) => editor.active_editor_mut(),
        Overlay::Subtask(flow) => flow.active_editor_mut(),
        Overlay::Workflow(flow) => flow.active_editor_mut(),
        Overlay::Research(flow) => flow.active_editor_mut(),
        _ => None,
    }
}

pub fn handle_overlay(state: &mut AppState, key: Key) -> Vec<Effect> {
    let action = state.keymap.resolve(key);
    let is_interrupt = matches!(action, Some(Action::Interrupt));

    match state.pop_overlay() {
        Some(Overlay::Approval {
            mut view,
            answer,
            mut scroll,
            opened_at_ms,
        }) => {
            if is_interrupt || matches!(key, Key::Esc) {
                let _ = answer.send(Answer::Reject);
                finish_approval(state);
                return Vec::new();
            }
            let now = crate::engine::now_ms().0.max(0) as u64;
            if is_approval_in_grace(opened_at_ms, now) && is_approval_commit_key(&key) {
                state.push_overlay(Overlay::Approval {
                    view,
                    answer,
                    scroll,
                    opened_at_ms,
                });
                return Vec::new();
            }
            match key {
                Key::Left => view.selection.move_up(),
                Key::Right => view.selection.move_down(),
                Key::Up => scroll = scroll.saturating_sub(1),
                Key::Down => scroll = scroll.saturating_add(1),
                Key::PageUp => scroll = scroll.saturating_sub(6),
                Key::PageDown => scroll = scroll.saturating_add(6),
                Key::Enter => {
                    let _ = answer.send(view.answer());
                    finish_approval(state);
                    return Vec::new();
                }
                Key::Char(ch) => {
                    if let Some(quick) = view.quick_answer(ch) {
                        let _ = answer.send(quick);
                        finish_approval(state);
                        return Vec::new();
                    }
                }
                _ => {}
            }
            state.push_overlay(Overlay::Approval {
                view,
                answer,
                scroll,
                opened_at_ms,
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
                Key::Up | Key::Left => selection.move_up(),
                Key::Down | Key::Right => selection.move_down(),
                Key::PageUp => scroll = scroll.saturating_sub(6),
                Key::PageDown => scroll = scroll.saturating_add(6),
                Key::Enter => {
                    let _ = answer.send(selection.selected_index() == Some(0));
                    return Vec::new();
                }
                Key::Char('1') => {
                    let _ = answer.send(true);
                    return Vec::new();
                }
                Key::Char('2') | Key::Char('n') | Key::Char('N') => {
                    let _ = answer.send(false);
                    return Vec::new();
                }
                _ => {}
            }
            state.push_overlay(Overlay::Trust {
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
                || matches!(key, Key::Esc | Key::Enter | Key::Char('?'))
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
            state.push_overlay(Overlay::Help { scroll });
            Vec::new()
        }
        Some(Overlay::Skills(mut view)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return Vec::new();
            }
            if matches!(
                key,
                Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End
            ) {
                view.clear_notice();
            }
            match key {
                Key::Up => view.move_up(),
                Key::Down => view.move_down(),
                Key::PageUp => view.move_page_up(8),
                Key::PageDown => view.move_page_down(8),
                Key::Home => {
                    view.select(0);
                    view.scroll_offset = None;
                }
                Key::End => {
                    view.select(view.rows.len().saturating_sub(1));
                    view.scroll_offset = None;
                }
                Key::Enter => {
                    if let Some(invocation) = view.selected_invocation().map(str::to_owned) {
                        if let Some(session) = state.active_session_mut() {
                            session.menu = None;
                            session.composer.set_text(&format!("{invocation} "));
                        }
                        return Vec::new();
                    }
                    if let Some(reason) = view
                        .selected_row()
                        .and_then(|row| row.unavailable_reason.clone())
                    {
                        view.set_notice(reason, false);
                    }
                }
                Key::Char('r') | Key::Char('R') => {
                    view.set_notice(rust_i18n::t!("skills.refreshing").to_string(), true);
                    state.push_overlay(Overlay::Skills(view));
                    return vec![Effect::RefreshSkills];
                }
                _ => {}
            }
            state.push_overlay(Overlay::Skills(view));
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
            state.push_overlay(Overlay::Diff { diff, scroll });
            Vec::new()
        }
        Some(Overlay::Context {
            report,
            totals,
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
            state.push_overlay(Overlay::Context {
                report,
                totals,
                scroll,
            });
            Vec::new()
        }
        Some(Overlay::TaskOutput { task, mut scroll }) => {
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
            state.push_overlay(Overlay::TaskOutput { task, scroll });
            Vec::new()
        }
        Some(Overlay::Btw(mut overlay)) => {
            if is_interrupt || matches!(key, Key::Esc) {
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
            state.push_overlay(Overlay::Btw(overlay));
            Vec::new()
        }
        Some(Overlay::SessionPicker(mut picker)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return Vec::new();
            }
            if matches!(key, Key::Ctrl('u')) {
                picker.set_filter("");
                state.push_overlay(Overlay::SessionPicker(picker));
                return Vec::new();
            }
            if handle_inline_editor_key(&mut picker.search_editor, key, action) {
                picker.sync_filter();
                state.push_overlay(Overlay::SessionPicker(picker));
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
                }
                Key::Char(character) => {
                    picker.search_editor.insert_char(character);
                    picker.sync_filter();
                }
                Key::Backspace => {
                    picker.search_editor.backspace();
                    picker.sync_filter();
                }
                _ => {}
            }
            state.push_overlay(Overlay::SessionPicker(picker));
            Vec::new()
        }
        Some(Overlay::ModelEffort(mut picker)) => {
            if is_interrupt {
                return finish_picker_continuation(state, picker.continuation, false, None);
            }
            let scope = picker.scope;
            let continuation = picker.continuation.clone();
            match handle_model_effort_key(&mut picker, key, action) {
                ModelEffortKeyOutcome::Close => {
                    return finish_picker_continuation(state, continuation, false, None);
                }
                ModelEffortKeyOutcome::SkipAutoMode => {
                    let next_after_auto =
                        crate::modes::next(ApprovalMode::Auto, is_bundled_variant());
                    return vec![write_mode(state, next_after_auto)];
                }
                ModelEffortKeyOutcome::Commit(commit) => {
                    return apply_model_effort_commit(state, commit, scope, continuation);
                }
                ModelEffortKeyOutcome::Consumed => {
                    state.push_overlay(Overlay::ModelEffort(picker));
                }
            }
            Vec::new()
        }
        Some(Overlay::Tree(mut tree)) => {
            if is_interrupt {
                return Vec::new();
            }
            if tree.show_keys {
                match key {
                    Key::Esc | Key::Char('?') => {
                        tree.show_keys = false;
                        tree.keys_scroll_offset = None;
                    }
                    Key::Up => tree.scroll_keys_up(1),
                    Key::Down => tree.scroll_keys_down(1),
                    Key::PageUp => tree.scroll_keys_up(6),
                    Key::PageDown => tree.scroll_keys_down(6),
                    _ => {}
                }
                state.push_overlay(Overlay::Tree(tree));
                return Vec::new();
            }
            if tree.search_active {
                match key {
                    Key::Esc => tree.clear_search(),
                    Key::Enter => tree.confirm_search(),
                    Key::Up => tree.move_up(),
                    Key::Down => tree.move_down(),
                    Key::Backspace => {
                        tree.search_editor.backspace();
                        tree.sync_search();
                    }
                    Key::Ctrl('u') => {
                        tree.search_editor.clear();
                        tree.sync_search();
                    }
                    Key::Char(ch) => {
                        tree.search_editor.insert_char(ch);
                        tree.sync_search();
                    }
                    _ => {
                        if handle_inline_editor_key(&mut tree.search_editor, key, action) {
                            tree.sync_search();
                        }
                    }
                }
                state.push_overlay(Overlay::Tree(tree));
                return Vec::new();
            }
            match key {
                Key::Esc => {
                    if !tree.search_editor.text().is_empty() {
                        tree.clear_search();
                        state.push_overlay(Overlay::Tree(tree));
                    }
                    return Vec::new();
                }
                Key::Up => tree.move_up(),
                Key::Down => tree.move_down(),
                Key::PageUp => tree.page_up(10),
                Key::PageDown => tree.page_down(10),
                Key::Left => tree.fold_or_parent(),
                Key::Right => tree.unfold_or_child(),
                Key::Tab => tree.cycle_filter_next(),
                Key::BackTab => tree.cycle_filter_prev(),
                Key::Char('[') => tree.jump_prev_branch(),
                Key::Char(']') => tree.jump_next_branch(),
                Key::Char('/') => tree.start_search(),
                Key::Char('?') => {
                    tree.show_keys = true;
                    tree.keys_scroll_offset = None;
                }
                Key::Enter => {
                    if let Some(node) = tree.selected_node() {
                        let session = state.tabs.active_id().unwrap_or("").to_owned();
                        match &node.rewind {
                            RewindAction::EditUser { parent, prefill } => {
                                return vec![Effect::Rewind {
                                    session,
                                    ordinal: *parent,
                                    prefill: Some(prefill.clone()),
                                }];
                            }
                            RewindAction::RewindTo(ordinal) => {
                                return vec![Effect::Rewind {
                                    session,
                                    ordinal: Some(*ordinal),
                                    prefill: None,
                                }];
                            }
                            RewindAction::Unavailable(reason) => {
                                state.set_toast(*reason, ToastKind::Warning);
                            }
                        }
                    }
                }
                _ => {}
            }
            state.push_overlay(Overlay::Tree(tree));
            Vec::new()
        }
        Some(Overlay::StudyOffer(mut offer)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                state.study = StudyPhase::Idle;
                return Vec::new();
            }
            let mut quick_choice = None;
            match key {
                Key::Up | Key::Left => offer.selection.move_up(),
                Key::Down | Key::Right => offer.selection.move_down(),
                Key::PageUp => offer.scroll = offer.scroll.saturating_sub(6),
                Key::PageDown => offer.scroll = offer.scroll.saturating_add(6),
                Key::Enter => quick_choice = Some(offer.choice()),
                Key::Char(ch @ '1'..='3') => {
                    offer
                        .selection
                        .select_position((ch as usize) - ('1' as usize));
                    quick_choice = Some(offer.choice());
                }
                _ => {}
            }
            if let Some(choice) = quick_choice {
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
            state.push_overlay(Overlay::StudyOffer(offer));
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
                state.push_overlay(Overlay::Subtask(flow));
                return Vec::new();
            }
            if let Some(editor) = flow.active_editor_mut()
                && handle_inline_editor_key(editor, key, action)
            {
                state.push_overlay(Overlay::Subtask(flow));
                return Vec::new();
            }
            match key {
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::PageUp => flow.move_page_up(),
                Key::PageDown => flow.move_page_down(),
                Key::Backspace => flow.backspace(),
                Key::Ctrl('u') => flow.clear_input(),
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
                            state.push_overlay(Overlay::Subtask(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.push_overlay(Overlay::Subtask(flow));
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
                state.push_overlay(Overlay::Workflow(flow));
                return Vec::new();
            }
            if let Some(editor) = flow.active_editor_mut()
                && handle_inline_editor_key(editor, key, action)
            {
                state.push_overlay(Overlay::Workflow(flow));
                return Vec::new();
            }
            match key {
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::PageUp => flow.move_page_up(),
                Key::PageDown => flow.move_page_down(),
                Key::Backspace => flow.backspace(),
                Key::Ctrl('u') => flow.clear_input(),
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
                            state.push_overlay(Overlay::Workflow(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.push_overlay(Overlay::Workflow(flow));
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
                state.push_overlay(Overlay::Research(flow));
                return Vec::new();
            }
            if let Some(editor) = flow.active_editor_mut()
                && handle_inline_editor_key(editor, key, action)
            {
                state.push_overlay(Overlay::Research(flow));
                return Vec::new();
            }
            match key {
                Key::Up => flow.move_up(),
                Key::Down => flow.move_down(),
                Key::Backspace => flow.backspace(),
                Key::Ctrl('u') => flow.clear_input(),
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
                            state.push_overlay(Overlay::Research(flow));
                            Vec::new()
                        }
                    };
                }
                _ => {}
            }
            state.push_overlay(Overlay::Research(flow));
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
                return cancel_login_continuation(flow.continuation);
            }
            handle_login(state, flow, key, action)
        }
        Some(Overlay::ExtensionSetup(flow)) => {
            if is_interrupt {
                return Vec::new();
            }
            handle_extension_setup(state, *flow, key)
        }
        Some(Overlay::Onboarding(flow)) => {
            if is_interrupt {
                state.drop_suspended_onboarding();
                return Vec::new();
            }
            handle_onboarding(state, *flow, key, action)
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

fn apply_model_effort_commit(
    state: &mut AppState,
    commit: ModelEffortCommit,
    scope: WriteScope,
    continuation: PickerContinuation,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    match commit {
        ModelEffortCommit::Inherit { slot } => {
            let msg = format!("{} now inherits parent model & effort", slot.label());
            state.set_toast(msg.clone(), ToastKind::Success);
            effects.push(Effect::ResetSettingMany {
                keys: vec![slot.model_key().to_owned(), slot.effort_key().to_owned()],
                scope,
            });
            effects.extend(finish_picker_continuation(
                state,
                continuation,
                true,
                Some(msg),
            ));
        }
        ModelEffortCommit::Set {
            slot,
            model,
            effort,
            effort_label,
        } => {
            let effort_val = format_effort(effort);
            let msg = format!(
                "{}: {model} ({effort_label}) [{}]",
                slot.label(),
                scope.as_str()
            );
            state.set_toast(msg.clone(), ToastKind::Success);
            if slot == ModelSlot::Primary {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                effects.push(Effect::SetModel {
                    session,
                    reference: model,
                    scope,
                });
                effects.push(Effect::WriteSetting {
                    key: slot.effort_key().to_owned(),
                    value: effort_val,
                    scope,
                });
            } else {
                if slot == ModelSlot::Reviewer {
                    state.reviewer_model_configured = true;
                }
                effects.push(Effect::WriteSettingMany {
                    entries: vec![
                        (slot.model_key().to_owned(), model),
                        (slot.effort_key().to_owned(), effort_val),
                    ],
                    scope,
                });
            }
            effects.extend(finish_picker_continuation(
                state,
                continuation,
                true,
                Some(msg),
            ));
        }
    }
    effects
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
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        if matches!(key, Key::Enter) {
            let outcome = editor.confirm_edit();
            return finish_plan(state, editor, outcome);
        }
        if matches!(key, Key::Ctrl('u')) {
            if let Some(inline) = editor.active_editor_mut() {
                inline.clear();
            }
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        if let Some(inline) = editor.active_editor_mut()
            && handle_inline_editor_key(inline, key, action)
        {
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            return Vec::new();
        }
        match key {
            Key::Backspace => editor.edit_backspace(),
            Key::Char(character) => editor.edit_input(&character.to_string()),
            _ => {}
        }
        state.push_overlay(Overlay::Plan(Box::new(editor)));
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
        Key::PageUp => {
            editor.move_page_up();
            crate::plans::PlanOutcome::None
        }
        Key::PageDown => {
            editor.move_page_down();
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
            state.push_overlay(Overlay::Plan(Box::new(editor)));
            vec![Effect::WritePlan { session, entries }]
        }
        crate::plans::PlanOutcome::Close => Vec::new(),
        crate::plans::PlanOutcome::None => {
            state.push_overlay(Overlay::Plan(Box::new(editor)));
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
            if let Some(onboarding) = state.find_onboarding_mut() {
                if advance_onboarding {
                    let index = onboarding.current.index();
                    onboarding.statuses[index] = crate::onboarding::StepStatus::Done;
                    onboarding.return_to_hub(index, status_message);
                } else {
                    onboarding.return_to_hub(onboarding.current.index(), status_message);
                }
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

pub(super) fn handle_inline_editor_key(
    editor: &mut Editor,
    key: Key,
    action: Option<Action>,
) -> bool {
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
