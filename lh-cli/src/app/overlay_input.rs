use lh_core::{Answer, ApprovalMode, WriteScope};

use super::{
    effect::Effect,
    state::*,
    update::{enter_auto_mode, start_study, write_mode},
};
use crate::{
    composer::Editor,
    config::{ConfigEdit, ConfigOutcome},
    keymap::Action,
    login::{LoginContinuation, LoginFlow, LoginOutcome},
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelEffortPicker, ModelEffortStage, ModelSlot,
        PickerContinuation,
        format_effort, handle_model_effort_key, handle_model_effort_paste, select_effort_option,
        select_model_row,
    },
    modes::{StudyChoice, StudyPhase},
    onboarding::{OnboardingStep, SetupFocus, edit_modes, permission_modes},
    terminal::{Key, MouseAction},
    tree::RewindAction,
    ui::{HitTarget, NavButton},
};


pub fn finish_approval(state: &mut AppState) {
    if let Some((view, answer)) = state.pending_approvals.pop_front() {
        state.overlay = Some(Overlay::Approval {
            view,
            answer,
            scroll: 0,
        });
    } else if let Some(suspended) = state.suspended_overlay.take() {
        state.overlay = Some(*suspended);
    }
}

pub fn handle_overlay_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
    let single_line = cleaned.replace('\n', " ");
    match &mut state.overlay {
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
        (Some(Overlay::StudyOffer(offer)), MouseAction::ScrollUp) => {
            offer.scroll = offer.scroll.saturating_sub(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollUp) => {
            overlay.scroll = overlay.scroll.saturating_sub(step);
        }
        (Some(Overlay::StudyOffer(offer)), MouseAction::ScrollDown) => {
            offer.scroll = offer.scroll.saturating_add(step);
        }
        (Some(Overlay::Btw(overlay)), MouseAction::ScrollDown) => {
            overlay.scroll = overlay.scroll.saturating_add(step);
        }
        _ => {}
    }
    Vec::new()
}


pub fn clamp_overlay_primary_scroll(state: &mut AppState, max_offset: usize) {
    match &mut state.overlay {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Diff { scroll, .. })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. })
        | Some(Overlay::Approval { scroll, .. })
        | Some(Overlay::Trust { scroll, .. }) => *scroll = (*scroll).min(max_offset),
        Some(Overlay::StudyOffer(offer)) => offer.scroll = offer.scroll.min(max_offset),
        Some(Overlay::Btw(overlay)) => overlay.scroll = overlay.scroll.min(max_offset),
        Some(Overlay::Onboarding(flow)) => flow.scroll = flow.scroll.min(max_offset),
        Some(Overlay::Skills(view)) => view.clamp_scroll(max_offset),
        _ => {}
    }
}

pub fn set_overlay_primary_scroll(state: &mut AppState, offset: usize) {
    match &mut state.overlay {
        Some(Overlay::Help { scroll })
        | Some(Overlay::Diff { scroll, .. })
        | Some(Overlay::Context { scroll, .. })
        | Some(Overlay::TaskOutput { scroll, .. })
        | Some(Overlay::Approval { scroll, .. })
        | Some(Overlay::Trust { scroll, .. }) => *scroll = offset,
        Some(Overlay::StudyOffer(offer)) => offer.scroll = offset,
        Some(Overlay::Btw(overlay)) => overlay.scroll = offset,
        Some(Overlay::Onboarding(flow)) => flow.scroll = offset,
        Some(Overlay::Skills(view)) => view.set_scroll(offset),
        _ => {}
    }
}


pub fn set_overlay_list_scroll(state: &mut AppState, offset: usize) {
    match &mut state.overlay {
        Some(Overlay::Tree(tree)) => tree.set_scroll(offset),
        Some(Overlay::Plan(editor)) => editor.set_scroll(offset),
        Some(Overlay::SessionPicker(picker)) => picker.set_scroll(offset),
        Some(Overlay::Login(flow)) => flow.set_scroll(offset),
        Some(Overlay::Subtask(flow)) => flow.set_scroll(offset),
        Some(Overlay::Workflow(flow)) => flow.set_scroll(offset),
        Some(Overlay::Research(flow)) => flow.set_scroll(offset),
        Some(Overlay::ModelEffort(picker)) => picker.set_list_scroll(offset),
        Some(Overlay::Onboarding(flow)) => {
            if flow.current == OnboardingStep::Model
                && let Some(picker) = flow.model_picker.as_mut()
            {
                picker.set_list_scroll(offset);
            }
        }
        _ => {}
    }
}

pub fn handle_overlay_click(state: &mut AppState, target: HitTarget, is_double: bool) -> Vec<Effect> {
    if matches!(&state.overlay, Some(Overlay::Onboarding(flow)) if flow.confirm_quit) {
        return Vec::new();
    }
    let mut activate = is_double;
    match target {
        HitTarget::HelpShortcut => {
            state.overlay = Some(Overlay::Help { scroll: 0 });
            return Vec::new();
        }
        HitTarget::HelpCommand(command) => {
            state.overlay = None;
            if let Some(session) = state.active_session_mut() {
                session.composer.set_text(&format!("/{command} "));
                session.menu = None;
            }
            return Vec::new();
        }
        HitTarget::NavButton(button) => {
            if let Some(Overlay::Onboarding(flow)) = &mut state.overlay {
                if let Some(picker) = &mut flow.model_picker {
                    picker.numeric_mode = false;
                }
                flow.focus = SetupFocus::Nav(button);
                return handle_overlay(state, Key::Enter);
            }
            return match button {
                NavButton::Back => handle_overlay(state, Key::Esc),
                NavButton::Next | NavButton::Finish | NavButton::Skip => {
                    handle_overlay(state, Key::Enter)
                }
            };
        }
        HitTarget::ApprovalChoice(index) => {
            if let Some(Overlay::Approval { view, .. }) = &mut state.overlay {
                view.selection.select_position(index);
            }
            activate = true;
        }
        HitTarget::TrustChoice(index) => {
            if let Some(Overlay::Trust { selection, .. }) = &mut state.overlay {
                selection.select_position(index);
            }
            activate = true;
        }
        HitTarget::StudyOfferChoice(index) => {
            if let Some(Overlay::StudyOffer(offer)) = &mut state.overlay {
                offer.selection.select_position(index);
            }
            activate = true;
        }
        HitTarget::ModelRow(index) => {
            match &mut state.overlay {
                Some(Overlay::ModelEffort(picker)) => {
                    activate |= select_model_row(picker, index);
                }
                Some(Overlay::Onboarding(flow)) => {
                    let content_focused = matches!(flow.focus, SetupFocus::Content);
                    flow.focus = SetupFocus::Content;
                    if let Some(picker) = &mut flow.model_picker {
                        activate |= content_focused && select_model_row(picker, index);
                    }
                }
                Some(Overlay::Config(surface)) => {
                    if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                        activate |= select_model_row(picker, index);
                    }
                }
                _ => {}
            }
        }
        HitTarget::ModelEffortOption(index) => {
            match &mut state.overlay {
                Some(Overlay::ModelEffort(picker)) => select_effort_option(picker, index),
                Some(Overlay::Onboarding(flow)) => {
                    flow.focus = SetupFocus::Content;
                    if let Some(picker) = &mut flow.model_picker {
                        select_effort_option(picker, index);
                    }
                }
                Some(Overlay::Config(surface)) => {
                    if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                        select_effort_option(picker, index);
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::OnboardingStep(index) => {
            if let Some(step) = OnboardingStep::ALL.get(index).copied()
                && matches!(state.overlay, Some(Overlay::Onboarding(_)))
                && let Some(Overlay::Onboarding(mut flow)) = state.overlay.take()
            {
                flow.jump_to(step);
                let effects = maybe_load_onboarding_step_models(state, &mut flow);
                state.overlay = Some(Overlay::Onboarding(flow));
                return effects;
            }
            activate = false;
        }
        HitTarget::OnboardingRow(index) => {
            if let Some(Overlay::Onboarding(flow)) = &mut state.overlay {
                let was_selected = matches!(flow.focus, SetupFocus::Content)
                    && flow.content_index == index;
                flow.focus = SetupFocus::Content;
                flow.content_index = index;
                activate |= was_selected
                    || flow.in_hub
                    || matches!(flow.current, OnboardingStep::Subagents | OnboardingStep::Extensions);
            }
        }
        HitTarget::ExtensionSetupRow(index) => {
            if let Some(Overlay::ExtensionSetup(flow)) = &mut state.overlay {
                let was_selected = flow.selection.selected_position() == index;
                flow.selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::ConfigRailPage(index) => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay
                && surface.edit.is_none()
            {
                surface.select_rail_page(index, state.width >= 100);
            }
            activate = false;
        }
        HitTarget::ConfigChoiceRow(index) => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay
                && let Some(ConfigEdit::Choice { selection, .. }) = &mut surface.edit
            {
                selection.select_position(index);
                activate = true;
            }
        }
        HitTarget::ConfigBodyRow(index) => {
            let mut toggle = false;
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                let was_selected = surface.route != crate::config::ConfigRoute::Hub
                    && surface.selection.selected_position() == index;
                if surface.route == crate::config::ConfigRoute::Hub {
                    surface.focus_body();
                } else {
                    surface.pane = crate::config::ConfigPane::Body;
                }
                surface.selection.select_position(index);
                toggle = surface.selected_item().is_some_and(|item| {
                    let action = item.space_action.as_ref().unwrap_or(&item.action);
                    matches!(
                        action,
                        crate::config::ConfigItemAction::ToggleBool { .. }
                            | crate::config::ConfigItemAction::ToggleAcpAgent { .. }
                            | crate::config::ConfigItemAction::ToggleToolInList { .. }
                    )
                });
                activate |= was_selected && !toggle;
            }
            if toggle {
                return handle_overlay(state, Key::Char(' '));
            }
        }
        HitTarget::ConfigScope(index) => {
            if let Some(Overlay::Config(surface)) = &mut state.overlay {
                surface.target_scope = if index == 0 {
                    WriteScope::Project
                } else {
                    WriteScope::Global
                };
                if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
                    picker.scope = surface.target_scope;
                }
            }
            activate = false;
        }
        HitTarget::TreeRow(index) => {
            if let Some(Overlay::Tree(tree)) = &mut state.overlay {
                let was_selected = tree.selected == index;
                tree.selected = index.min(tree.rows.len().saturating_sub(1));
                activate |= was_selected;
            }
        }
        HitTarget::TreeFoldToggle(index) => {
            if let Some(Overlay::Tree(tree)) = &mut state.overlay {
                tree.selected = index.min(tree.rows.len().saturating_sub(1));
                if tree.rows.get(index).is_some_and(|row| row.folded) {
                    tree.unfold_or_child();
                } else {
                    tree.fold_or_parent();
                }
                activate = false;
            }
        }
        HitTarget::TreeFilter(index) => {
            if let Some(Overlay::Tree(tree)) = &mut state.overlay
                && let Some(filter) = crate::tree::TreeFilterMode::ALL.get(index).copied()
            {
                tree.set_filter(filter);
                activate = false;
            }
        }
        HitTarget::SessionRow(index) => {
            if let Some(Overlay::SessionPicker(picker)) = &mut state.overlay {
                let was_selected = picker.selection.selected_position() == index;
                picker.selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::PlanRow(index) => {
            if let Some(Overlay::Plan(editor)) = &mut state.overlay
                && index < editor.entries.len()
            {
                let was_selected = editor.selected == index;
                editor.selected = index;
                activate |= was_selected;
            }
        }
        HitTarget::PlanStatusToggle(index) => {
            if let Some(Overlay::Plan(editor)) = &mut state.overlay
                && index < editor.entries.len()
            {
                editor.selected = index;
                return handle_overlay(state, Key::Char(' '));
            }
        }
        HitTarget::LoginRow(index) => {
            if let Some(Overlay::Login(flow)) = &mut state.overlay
                && let crate::login::LoginStage::SelectProvider { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::LoginChoiceRow(_) => {
            activate = false;
        }
        HitTarget::FormField(field) => {
            match &mut state.overlay {
                Some(Overlay::Login(flow)) => {
                    if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                        form.dialog.focus_field(field);
                    }
                }
                Some(Overlay::ExtensionSetup(flow)) => {
                    if let Some(dialog) = flow.active_form_dialog() {
                        dialog.focus_field(field);
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::FormChoiceOption { field, option } => {
            match &mut state.overlay {
                Some(Overlay::Login(flow)) => {
                    if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                        form.dialog.choose_option(field, option);
                    }
                }
                Some(Overlay::ExtensionSetup(flow)) => {
                    if let Some(dialog) = flow.active_form_dialog() {
                        dialog.choose_option(field, option);
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::FormToggleOption { field, option } => {
            match &mut state.overlay {
                Some(Overlay::Login(flow)) => {
                    if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
                        form.dialog.toggle_option(field, option);
                    }
                }
                Some(Overlay::ExtensionSetup(flow)) => {
                    if let Some(dialog) = flow.active_form_dialog() {
                        dialog.toggle_option(field, option);
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::FormSubmit => {
            if matches!(state.overlay, Some(Overlay::Login(_) | Overlay::ExtensionSetup(_))) {
                return handle_overlay(state, Key::CtrlEnter);
            }
            activate = false;
        }
        HitTarget::FormCancel => {
            if matches!(state.overlay, Some(Overlay::Login(_) | Overlay::ExtensionSetup(_))) {
                return handle_overlay(state, Key::Esc);
            }
            activate = false;
        }
        HitTarget::SubtaskRow(index) => {
            if let Some(Overlay::Subtask(flow)) = &mut state.overlay
                && let crate::subtask::SubtaskStage::SelectAgent { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::WorkflowRow(index) => {
            if let Some(Overlay::Workflow(flow)) = &mut state.overlay
                && let crate::workflows::WorkflowStage::SelectWorkflow { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::ResearchRow(index) => {
            if let Some(Overlay::Research(flow)) = &mut state.overlay
                && let crate::research::ResearchStage::SelectDepth { selection, .. } = &mut flow.stage
            {
                let was_selected = selection.selected_position() == index;
                selection.select_position(index);
                activate |= was_selected;
            }
        }
        HitTarget::ChipOption { group: 0, index } => {
            let scope = if index == 0 {
                lh_core::WriteScope::Project
            } else {
                lh_core::WriteScope::Global
            };
            match &mut state.overlay {
                Some(Overlay::ModelEffort(picker)) => picker.scope = scope,
                Some(Overlay::Onboarding(flow)) => {
                    flow.scope = scope;
                    if let Some(picker) = &mut flow.model_picker {
                        picker.scope = scope;
                    }
                }
                _ => {}
            }
            activate = false;
        }
        HitTarget::SegmentedOption { group: 1, index } => {
            if let Some(Overlay::Onboarding(flow)) = &mut state.overlay
                && flow.current == OnboardingStep::Subagents
            {
                let value = if index == 0 {
                    Some("lh".to_owned())
                } else {
                    state
                        .acp_agents
                        .iter()
                        .filter(|agent| agent.enabled)
                        .nth(index.saturating_sub(1))
                        .map(|agent| agent.name.clone())
                };
                if let Some(value) = value {
                    let scope = flow.scope;
                    return vec![Effect::WriteSetting {
                        key: "subagents.backend".to_owned(),
                        value,
                        scope,
                    }];
                }
            }
            activate = false;
        }
        HitTarget::ActionHint(index) => {
            if let Some(Overlay::Config(surface)) = &state.overlay {
                if let Some(key) = crate::config::config_hint_key(surface, state.width >= 100, index)
                    .and_then(config_key_from_hint)
                {
                    return handle_overlay(state, key);
                }
                activate = false;
            } else {
                activate = true;
            }
        }
        HitTarget::ChipOption { .. } | HitTarget::SegmentedOption { .. } => {
            activate = true;
        }
        HitTarget::SkillRow(index) => {
            if let Some(Overlay::Skills(view)) = &mut state.overlay {
                let was_selected = view.selected == index;
                view.select(index);
                activate |= was_selected;
            }
        }
        HitTarget::SkillPrefill => {
            return handle_overlay(state, Key::Enter);
        }
        HitTarget::SkillRefresh => {
            return handle_overlay(state, Key::Char('r'));
        }
        HitTarget::SkillClose => {
            return handle_overlay(state, Key::Esc);
        }
        HitTarget::OverlayKey(key) => {
            return handle_overlay(state, key);
        }
        _ => activate = false,
    }
    if activate {
        handle_overlay(state, Key::Enter)
    } else {
        Vec::new()
    }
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
            if flow.current == OnboardingStep::Model
                && matches!(flow.focus, SetupFocus::Content)
            {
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

    match state.overlay.take() {
        Some(Overlay::Approval {
            mut view,
            answer,
            mut scroll,
        }) => {
            if is_interrupt || matches!(key, Key::Esc) {
                let _ = answer.send(Answer::Reject);
                finish_approval(state);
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
            state.overlay = Some(Overlay::Help { scroll });
            Vec::new()
        }
        Some(Overlay::Skills(mut view)) => {
            if is_interrupt || matches!(key, Key::Esc) {
                return Vec::new();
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
                }
                Key::Char('r') | Key::Char('R') => {
                    state.overlay = Some(Overlay::Skills(view));
                    return vec![Effect::RefreshSkills];
                }
                _ => {}
            }
            state.overlay = Some(Overlay::Skills(view));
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
            state.overlay = Some(Overlay::Context {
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
            state.overlay = Some(Overlay::TaskOutput { task, scroll });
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
            if matches!(key, Key::Ctrl('u')) {
                picker.set_filter("");
                state.overlay = Some(Overlay::SessionPicker(picker));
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
                        crate::modes::next(ApprovalMode::Auto, cfg!(feature = "bundled"));
                    return vec![write_mode(state, next_after_auto)];
                }
                ModelEffortKeyOutcome::Commit(commit) => {
                    return apply_model_effort_commit(state, commit, scope, continuation);
                }
                ModelEffortKeyOutcome::Consumed => {
                    state.overlay = Some(Overlay::ModelEffort(picker));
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
                state.overlay = Some(Overlay::Tree(tree));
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
                state.overlay = Some(Overlay::Tree(tree));
                return Vec::new();
            }
            match key {
                Key::Esc => {
                    if !tree.search_editor.text().is_empty() {
                        tree.clear_search();
                        state.overlay = Some(Overlay::Tree(tree));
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
            state.overlay = Some(Overlay::Tree(tree));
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
                    offer.selection.select_position((ch as usize) - ('1' as usize));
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
                return cancel_login_continuation(state, flow.continuation);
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
                state.pending_onboarding = None;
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
                keys: vec![
                    slot.model_key().to_owned(),
                    slot.effort_key().to_owned(),
                ],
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
            Key::Ctrl('u') => {
                if let Some(inline) = editor.active_editor_mut() {
                    inline.clear();
                }
            }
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
    if matches!(surface.edit, Some(ConfigEdit::ModelEffort(_))) {
        if let Some(ConfigEdit::ModelEffort(picker)) = &mut surface.edit {
            match handle_model_effort_key(picker, key, action) {
                ModelEffortKeyOutcome::Close => {
                    surface.cancel();
                }
                ModelEffortKeyOutcome::Commit(commit) => {
                    let outcome = match commit {
                        ModelEffortCommit::Inherit { slot } => ConfigOutcome::ResetSlot {
                            slot,
                            scope: picker.scope,
                        },
                        ModelEffortCommit::Set {
                            slot,
                            model,
                            effort,
                            ..
                        } => ConfigOutcome::WriteMany {
                            entries: vec![
                                (slot.model_key().to_owned(), model),
                                (slot.effort_key().to_owned(), format_effort(effort)),
                            ],
                            scope: picker.scope,
                        },
                    };
                    surface.edit = None;
                    return finish_config(state, surface, outcome);
                }
                ModelEffortKeyOutcome::SkipAutoMode => {}
                ModelEffortKeyOutcome::Consumed => {
                    surface.target_scope = picker.scope;
                    if matches!(key, Key::Char(_) | Key::Backspace | Key::Ctrl('u')) {
                        surface.model_list_scroll = None;
                        surface.editor_scroll = None;
                    }
                }
            }
        }
        state.overlay = Some(Overlay::Config(Box::new(surface)));
        return Vec::new();
    }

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

    let split_layout = state.width >= 100;
    surface.normalize_layout(split_layout);
    if matches!(key, Key::Char('?')) {
        state.overlay = Some(Overlay::Help { scroll: 0 });
        return Vec::new();
    }
    if split_layout {
        match key {
            Key::Left => {
                surface.focus_rail();
                state.overlay = Some(Overlay::Config(Box::new(surface)));
                return Vec::new();
            }
            Key::Right => {
                surface.focus_body();
                state.overlay = Some(Overlay::Config(Box::new(surface)));
                return Vec::new();
            }
            Key::Tab => {
                if surface.pane == crate::config::ConfigPane::Rail {
                    surface.focus_body();
                } else {
                    surface.focus_rail();
                }
                state.overlay = Some(Overlay::Config(Box::new(surface)));
                return Vec::new();
            }
            _ => {}
        }
    }

    match key {
        Key::Esc => {
            let outcome = surface.cancel_with_split(split_layout);
            return finish_config(state, surface, outcome);
        }
        Key::Ctrl('s') => surface.toggle_scope(),
        Key::Ctrl('l') => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            return vec![Effect::LoadConfig(None)];
        }
        Key::Ctrl('r') => {
            let outcome = surface.reset_selected();
            return finish_config(state, surface, outcome);
        }
        Key::Char(' ') => {
            let outcome = surface.toggle_selected_space();
            if !matches!(outcome, ConfigOutcome::None) {
                return finish_config(state, surface, outcome);
            }
        }
        Key::Up => surface.move_up(),
        Key::Down => surface.move_down(),
        Key::PageUp => surface.move_page_up(),
        Key::PageDown => surface.move_page_down(),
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
            let primary_model = entries
                .iter()
                .find(|(k, _)| k == "model")
                .map(|(_, v)| v.clone());
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            let mut effects = vec![Effect::WriteConfigMany { entries, scope }];
            if let Some(reference) = primary_model {
                let session = state.tabs.active_id().unwrap_or("").to_owned();
                effects.push(Effect::SetModel {
                    session,
                    reference,
                    scope,
                });
            }
            effects
        }
        ConfigOutcome::Reset { key, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfig { key, scope }]
        }
        ConfigOutcome::ResetMany { keys, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfigMany { keys, scope }]
        }
        ConfigOutcome::ResetSlot { slot, scope } => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::ResetConfigMany {
                keys: vec![
                    slot.model_key().to_owned(),
                    slot.effort_key().to_owned(),
                ],
                scope,
            }]
        }
        ConfigOutcome::Revoke(entry) => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::RevokeGrant(entry)]
        }
        ConfigOutcome::OpenModelSlot { slot, scope } => {
            let resolved = crate::models::resolve_slot(slot, &surface.snapshot.keys);
            let inherited_summary = slot.parent().map(|parent| {
                let p = crate::models::resolve_slot(parent, &surface.snapshot.keys);
                match p.model {
                    Some(m) => format!(
                        "{} · {}",
                        crate::models::short_model_name(&m),
                        crate::models::effort_label(p.effort)
                    ),
                    None => "(unset)".to_owned(),
                }
            });
            let provider_names: Vec<String> =
                state.providers.iter().map(|p| p.id.clone()).collect();
            let picker = ModelEffortPicker::loading(
                slot,
                resolved.model,
                inherited_summary,
                resolved.effort,
                provider_names,
                scope,
                ModelEffortStage::ChooseModel,
                PickerContinuation::Close,
            );
            surface.open_model_effort(picker);
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::LoadConfigModelSlot { slot, scope }]
        }
        ConfigOutcome::ReloadExtensions => {
            state.overlay = Some(Overlay::Config(Box::new(surface)));
            vec![Effect::ReloadExtensions]
        }
        ConfigOutcome::OpenExtensionSetup => {
            let continuation = crate::extension_setup::ExtensionSetupContinuation::ReturnToConfig {
                route: surface.route.clone(),
                scope: surface.target_scope,
                onboarding_entry_page: surface.onboarding_entry_page,
            };
            state.overlay = Some(Overlay::ExtensionSetup(Box::new(
                crate::extension_setup::ExtensionSetupFlow::new(continuation),
            )));
            Vec::new()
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
                && let Some(onboarding) = state.pending_onboarding.take()
            {
                state.overlay = Some(Overlay::Onboarding(Box::new(onboarding)));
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
    if let crate::login::LoginStage::CustomProvider(form) = &mut flow.stage {
        match form.dialog.handle_key(key) {
            crate::ui::FormOutcome::Submitted(values) => {
                let spec = crate::login::CustomProviderForm::spec_from_values(&values);
                state.overlay = Some(Overlay::Login(flow));
                return vec![Effect::CreateCustomProvider(spec)];
            }
            crate::ui::FormOutcome::Cancelled => {
                if matches!(flow.cancel(), LoginOutcome::Close) {
                    return cancel_login_continuation(state, flow.continuation);
                }
                state.overlay = Some(Overlay::Login(flow));
                return Vec::new();
            }
            crate::ui::FormOutcome::Consumed | crate::ui::FormOutcome::Ignored => {
                state.overlay = Some(Overlay::Login(flow));
                return Vec::new();
            }
        }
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
        Key::Ctrl('u') => flow.clear_input(),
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

fn close_extension_setup(
    state: &mut AppState,
    continuation: crate::extension_setup::ExtensionSetupContinuation,
) -> Vec<Effect> {
    match continuation {
        crate::extension_setup::ExtensionSetupContinuation::Close => Vec::new(),
        crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding => {
            if let Some(onboarding) = state.pending_onboarding.take() {
                state.overlay = Some(Overlay::Onboarding(Box::new(onboarding)));
            }
            Vec::new()
        }
        crate::extension_setup::ExtensionSetupContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message: None,
        }))],
    }
}

fn handle_extension_setup(
    state: &mut AppState,
    mut flow: crate::extension_setup::ExtensionSetupFlow,
    key: Key,
) -> Vec<Effect> {
    use crate::extension_setup::ExtensionSetupOutcome;
    match flow.handle_key(key) {
        ExtensionSetupOutcome::None => {
            state.overlay = Some(Overlay::ExtensionSetup(Box::new(flow)));
            Vec::new()
        }
        ExtensionSetupOutcome::Close => close_extension_setup(state, flow.continuation),
        ExtensionSetupOutcome::OpenAiAuthoring => {
            state.pending_onboarding = None;
            if let Some(session) = state.active_session_mut() {
                session.composer.set_text("/extension-authoring ");
            }
            Vec::new()
        }
        ExtensionSetupOutcome::CreateCustomProvider(spec) => {
            state.overlay = Some(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::CreateCustomProvider(spec)]
        }
        ExtensionSetupOutcome::WriteExternalAgent { entries, scope } => {
            let mut effects = close_extension_setup(state, flow.continuation);
            effects.push(Effect::WriteSettingMany { entries, scope });
            effects
        }
        ExtensionSetupOutcome::CreateStarter { spec, scope } => {
            state.overlay = Some(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::CreateStarterExtension { spec, scope }]
        }
        ExtensionSetupOutcome::Install { source, scope } => {
            state.overlay = Some(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::InstallExtension { source, scope }]
        }
    }
}

fn commit_onboarding_model(
    state: &AppState,
    flow: &mut crate::onboarding::OnboardingFlow,
) -> Option<Vec<Effect>> {
    let picker = flow.model_picker.as_mut()?;
    if let Some(ModelEffortCommit::Set {
        slot,
        model,
        effort,
        ..
    }) = picker.commit()
    {
        let scope = picker.scope;
        let session = state.tabs.active_id().unwrap_or("").to_owned();
        return Some(vec![
            Effect::SetModel {
                session,
                reference: model,
                scope,
            },
            Effect::WriteSetting {
                key: slot.effort_key().to_owned(),
                value: format_effort(effort),
                scope,
            },
        ]);
    }
    None
}

fn ensure_onboarding_selection_visible(
    state: &AppState,
    flow: &mut crate::onboarding::OnboardingFlow,
) {
    if flow.current == OnboardingStep::Model || !matches!(flow.focus, SetupFocus::Content) {
        return;
    }
    let rows = crate::onboarding::row_lines_for_step(
        flow.current,
        state.providers.len(),
        &state.acp_agents,
        &state.extensions,
    );
    let Some((line_index, _)) = rows
        .iter()
        .find(|(_, row_index)| *row_index == flow.content_index)
        .copied()
    else {
        return;
    };
    let description_lines = crate::onboarding::onboarding_description_lines(
        flow.current,
        state.width as usize,
    );
    let viewport = (state.height as usize)
        .saturating_sub(9 + description_lines.len() + usize::from(flow.status_message.is_some()))
        .max(1);
    if line_index < flow.scroll {
        flow.scroll = line_index;
    } else if line_index >= flow.scroll + viewport {
        flow.scroll = line_index + 1 - viewport;
    }
}

fn handle_onboarding(
    state: &mut AppState,
    mut flow: crate::onboarding::OnboardingFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let has_provider = state.providers.iter().any(|p| p.configured);
    let has_model = state
        .active_session()
        .is_some_and(|s| !s.model.is_empty() && s.model != "no model");

    if flow.confirm_quit {
        if matches!(key, Key::Enter) {
            state.pending_onboarding = None;
            return Vec::new();
        }
        if matches!(key, Key::Esc) {
            flow.confirm_quit = false;
        }
        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if matches!(key, Key::Ctrl('s')) {
        flow.scope = match flow.scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
        if let Some(picker) = &mut flow.model_picker {
            picker.scope = flow.scope;
        }
        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if flow.in_hub {
        match key {
            Key::Up => flow.move_content_up(7),
            Key::Down | Key::Tab => flow.move_content_down(7),
            Key::BackTab => flow.move_content_up(7),
            Key::Enter => {
                let selected = flow.content_index.min(6);
                if selected == 6 {
                    if has_provider && has_model {
                        state.pending_onboarding = None;
                        return Vec::new();
                    }
                    let missing = if has_provider { 1 } else { 0 };
                    flow.content_index = missing;
                    flow.status_message = Some((
                        rust_i18n::t!("onboarding.hub_start_locked").to_string(),
                        true,
                    ));
                } else if let Some(step) = OnboardingStep::ALL.get(selected).copied() {
                    if step == OnboardingStep::Extensions {
                        state.pending_onboarding = Some(flow);
                        state.overlay = Some(Overlay::ExtensionSetup(Box::new(
                            crate::extension_setup::ExtensionSetupFlow::new(
                                crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding,
                            ),
                        )));
                        return Vec::new();
                    }
                    flow.open_step(step);
                    flow.sync_content_index_for_step(&state.mode, &state.edit_mode);
                    let effects = maybe_load_onboarding_step_models(state, &mut flow);
                    state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                    return effects;
                }
            }
            Key::Esc => {
                if has_provider && has_model {
                    state.pending_onboarding = None;
                    return Vec::new();
                }
                flow.confirm_quit = true;
            }
            _ => {}
        }
        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if matches!(key, Key::Tab) {
        if let Some(picker) = &mut flow.model_picker {
            picker.numeric_mode = false;
        }
        flow.toggle_focus();
        ensure_onboarding_selection_visible(state, &mut flow);
        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    let numeric_effort_active = flow.current == OnboardingStep::Model
        && flow
            .model_picker
            .as_ref()
            .is_some_and(|picker| picker.numeric_mode);
    let effort_stage_active = flow.current == OnboardingStep::Model
        && flow
            .model_picker
            .as_ref()
            .is_some_and(|picker| picker.in_effort_stage());
    if matches!(key, Key::Esc) && !numeric_effort_active && !effort_stage_active {
        flow.return_to_hub(flow.current.index(), None);
        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if let SetupFocus::Nav(button) = flow.focus {
        match key {
            Key::Left => flow.nav_left(),
            Key::Right => flow.nav_right(),
            Key::Up => {
                flow.focus = SetupFocus::Content;
                ensure_onboarding_selection_visible(state, &mut flow);
            }
            Key::Enter => match button {
                NavButton::Back => {
                    flow.go_back();
                    let effects = maybe_load_onboarding_step_models(state, &mut flow);
                    state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                    return effects;
                }
                NavButton::Skip => {
                    flow.skip_step();
                    let effects = maybe_load_onboarding_step_models(state, &mut flow);
                    state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                    return effects;
                }
                NavButton::Next => {
                    if flow.can_advance(has_provider, has_model) {
                        let mut effects = if flow.current == OnboardingStep::Model
                            && !has_model
                            && flow.status_of(OnboardingStep::Model) != crate::onboarding::StepStatus::Done
                        {
                            let Some(effects) = commit_onboarding_model(state, &mut flow) else {
                                state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                                return Vec::new();
                            };
                            effects
                        } else {
                            Vec::new()
                        };
                        flow.go_next();
                        effects.extend(maybe_load_onboarding_step_models(state, &mut flow));
                        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                        return effects;
                    }
                }
                NavButton::Finish if flow.can_advance(has_provider, has_model) => {
                    state.pending_onboarding = None;
                    return Vec::new();
                }
                NavButton::Finish => {}
            },
            _ => {}
        }
        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    match flow.current {
        OnboardingStep::Provider => {
            let count = state.providers.len() + 1;
            match key {
                Key::Up => flow.move_content_up(count),
                Key::Down => flow.move_content_down(count),
                Key::Enter => {
                    let selected_idx = flow.content_index;
                    state.pending_onboarding = Some(flow);
                    let mut login = LoginFlow::with_continuation(
                        state.providers.clone(),
                        false,
                        LoginContinuation::ReturnToOnboarding,
                    );
                    login.direct_from_onboarding = true;
                    let moves = if selected_idx < state.providers.len() {
                        selected_idx
                    } else {
                        state.providers.len()
                    };
                    for _ in 0..moves {
                        login.move_down();
                    }
                    let outcome = login.confirm();
                    state.overlay = Some(Overlay::Login(login));
                    if let LoginOutcome::BeginSubscription { provider_id, method } = outcome {
                        return vec![Effect::BeginSubscription {
                            provider: provider_id,
                            method,
                        }];
                    }
                    return Vec::new();
                }
                _ => {}
            }
        }
        OnboardingStep::Model => {
            if flow.model_picker.is_none() {
                let effects = maybe_load_onboarding_step_models(state, &mut flow);
                state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                return effects;
            }
            if let Some(picker) = &mut flow.model_picker {
                match handle_model_effort_key(picker, key, action) {
                    ModelEffortKeyOutcome::Commit(commit) => {
                        if let ModelEffortCommit::Set {
                            slot,
                            model,
                            effort,
                            ..
                        } = commit
                        {
                            let scope = picker.scope;
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            flow.return_to_hub(
                                6,
                                Some(rust_i18n::t!("onboarding.hub_saved_model").to_string()),
                            );
                            state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                            return vec![
                                Effect::SetModel {
                                    session,
                                    reference: model,
                                    scope,
                                },
                                Effect::WriteSetting {
                                    key: slot.effort_key().to_owned(),
                                    value: format_effort(effort),
                                    scope,
                                },
                            ];
                        }
                    }
                    ModelEffortKeyOutcome::Close
                    | ModelEffortKeyOutcome::SkipAutoMode
                    | ModelEffortKeyOutcome::Consumed => {}
                }
            }
        }
        OnboardingStep::Permissions => {
            let modes = permission_modes();
            match key {
                Key::Up => flow.move_content_up(modes.len()),
                Key::Down => flow.move_content_down(modes.len()),
                Key::Enter => {
                    if let Some((mode_id, _, _)) = modes.get(flow.content_index) {
                        flow.return_to_hub(
                            2,
                            Some(rust_i18n::t!("onboarding.hub_saved_permissions").to_string()),
                        );
                        let scope = flow.scope;
                        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: "approval.mode".to_owned(),
                            value: (*mode_id).to_owned(),
                            scope,
                        }];
                    }
                }
                _ => {}
            }
        }
        OnboardingStep::Editing => {
            let modes = edit_modes();
            match key {
                Key::Up => flow.move_content_up(modes.len()),
                Key::Down => flow.move_content_down(modes.len()),
                Key::Enter => {
                    if let Some((mode_id, _, _)) = modes.get(flow.content_index) {
                        flow.return_to_hub(
                            3,
                            Some(rust_i18n::t!("onboarding.hub_saved_editing").to_string()),
                        );
                        let scope = flow.scope;
                        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: "edit.mode".to_owned(),
                            value: (*mode_id).to_owned(),
                            scope,
                        }];
                    }
                }
                _ => {}
            }
        }
        OnboardingStep::Subagents => {
            let has_backend = state.acp_agents.iter().any(|agent| agent.enabled);
            let total_rows = 1 + usize::from(has_backend) + state.acp_agents.len();
            match key {
                Key::Up => flow.move_content_up(total_rows),
                Key::Down => flow.move_content_down(total_rows),
                Key::Left | Key::Right
                    if has_backend && flow.content_index == 1 =>
                {
                    let mut runners = vec!["lh".to_owned()];
                    for agent in &state.acp_agents {
                        if agent.enabled {
                            runners.push(agent.name.clone());
                        }
                    }
                    if runners.len() > 1 {
                        let current_pos = runners
                            .iter()
                            .position(|r| r == &state.subagent_runner)
                            .unwrap_or(0);
                        let next_pos = if matches!(key, Key::Right) {
                            (current_pos + 1) % runners.len()
                        } else {
                            (current_pos + runners.len() - 1) % runners.len()
                        };
                        let scope = flow.scope;
                        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: "subagents.backend".to_owned(),
                            value: runners[next_pos].clone(),
                            scope,
                        }];
                    }
                }
                Key::Char(' ') | Key::Enter => {
                    let idx = flow.content_index;
                    let scope = flow.scope;
                    state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                    if idx == 0 {
                        let next_val = if state.subagent_general_enabled {
                            "false"
                        } else {
                            "true"
                        };
                        return vec![Effect::WriteSetting {
                            key: "subagents.general.enabled".to_owned(),
                            value: next_val.to_owned(),
                            scope,
                        }];
                    }
                    if has_backend && idx == 1 {
                        let mut runners = vec!["lh".to_owned()];
                        for agent in &state.acp_agents {
                            if agent.enabled {
                                runners.push(agent.name.clone());
                            }
                        }
                        let current_pos = runners
                            .iter()
                            .position(|r| r == &state.subagent_runner)
                            .unwrap_or(0);
                        let next_runner = runners[(current_pos + 1) % runners.len()].clone();
                        return vec![Effect::WriteSetting {
                            key: "subagents.backend".to_owned(),
                            value: next_runner,
                            scope,
                        }];
                    }
                    let agent_idx = idx.saturating_sub(if has_backend { 2 } else { 1 });
                    if let Some(agent) = state.acp_agents.get(agent_idx) {
                        let next_val = if agent.enabled { "false" } else { "true" };
                        return vec![Effect::WriteSetting {
                            key: format!("subagents.external.{}.enabled", agent.name),
                            value: next_val.to_owned(),
                            scope,
                        }];
                    }
                    return Vec::new();
                }
                _ => {}
            }
        }
        OnboardingStep::Extensions => {
            let total = state.extensions.len().max(1);
            match key {
                Key::Up => flow.move_content_up(total),
                Key::Down => flow.move_content_down(total),
                Key::Char(' ') | Key::Enter => {
                    if let Some(ext) = crate::onboarding::flat_ordered_extensions(&state.extensions)
                        .get(flow.content_index)
                        && let Some(agent) = &ext.acp_agent
                    {
                        let next_val = if agent.enabled { "false" } else { "true" };
                        let key_name = format!("subagents.external.{}.enabled", agent.name);
                        let scope = flow.scope;
                        state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: key_name,
                            value: next_val.to_owned(),
                            scope,
                        }];
                    }
                }
                _ => {}
            }
        }
    }

    if matches!(key, Key::Up | Key::Down) {
        ensure_onboarding_selection_visible(state, &mut flow);
    }
    state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
    Vec::new()
}

pub(crate) fn maybe_load_onboarding_step_models(
    state: &AppState,
    flow: &mut crate::onboarding::OnboardingFlow,
) -> Vec<Effect> {
    flow.sync_content_index_for_step(&state.mode, &state.edit_mode);
    if flow.current != OnboardingStep::Model || flow.model_picker.is_some() {
        return Vec::new();
    }
    let active_model = state
        .active_session()
        .map(|s| s.model.clone())
        .filter(|m| !m.is_empty() && m != "no model");
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    flow.set_model_picker(ModelEffortPicker::loading(
        ModelSlot::Primary,
        active_model,
        None,
        state.thinking,
        provider_names,
        flow.scope,
        ModelEffortStage::ChooseModel,
        PickerContinuation::ReturnToOnboarding,
    ));
    vec![Effect::LoadOnboardingModels { scope: flow.scope }]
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
            if let Some(onboarding) = state.pending_onboarding.take() {
                state.overlay = Some(Overlay::Onboarding(Box::new(onboarding)));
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
                    onboarding.mark_current_done_and_focus_next();
                }
                state.overlay = Some(Overlay::Onboarding(Box::new(onboarding)));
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

fn config_key_from_hint(key: &str) -> Option<Key> {
    match key {
        "enter" => Some(Key::Enter),
        "esc" => Some(Key::Esc),
        "space" => Some(Key::Char(' ')),
        "ctrl+s" => Some(Key::Ctrl('s')),
        "ctrl+r" => Some(Key::Ctrl('r')),
        "tab" => Some(Key::Tab),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        _ => None,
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
