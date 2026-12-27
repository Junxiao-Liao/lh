use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::terminal::Key;

use super::{ScrollbarMetrics, drawn_text::drawn_rows};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayInputMetrics {
    pub row: u16,
    pub start_col: u16,
    pub inner_width: usize,
    pub prefix_cols: usize,
    pub masked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Composer,
    StatusMode,
    StatusModel,
    StatusContext,
    StatusBrief,
    ScrollBottomButton,
    WelcomeCommand(&'static str),
    TaskFooterRow(usize),
    TasksFooterFocus,
    MainKey(Key),
    CompletionItem(usize),
    TranscriptToggleBlock(usize),
    ToastDismiss,
    Scope(lh_core::api::config::WriteScope),
    InlineInput(OverlayInputMetrics),
    ApprovalChoice(usize),
    QuestionTab(usize),
    QuestionOption(usize),
    QuestionNote,
    ModelRow(usize),
    ModelEffortOption(usize),
    OnboardingRow(usize),
    OnboardingQuit(crate::onboarding::QuitChoice),
    ExtensionSetupRow(usize),
    ConfigRailPage(usize),
    ConfigBodyRow(usize),
    ConfigChoiceRow(usize),
    SkillRow(usize),
    TreeRow(usize),
    TreeFoldToggle(usize),
    TreeFilter(usize),
    SessionRow(usize),
    PlanRow(usize),
    PlanStatusToggle(usize),
    LoginRow(usize),
    SubtaskRow(usize),
    DynamicWorkflowRow(usize),
    OverlayKey(Key),
    FormField(usize),
    FormChoiceOption { field: usize, option: usize },
    FormToggleOption { field: usize, option: usize },
    FormSubmit,
    FormCancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollZone {
    Transcript,
    CompletionMenu,
    TasksFooter,
    OverlayPrimary,
    OverlayList,
    ConfigRail,
    ConfigBody,
    ConfigModelList,
}

pub type ScrollbarZone = ScrollZone;

#[derive(Clone, Debug)]
struct ClickTarget {
    area: Rect,
    drawn_rows: Option<Vec<Rect>>,
    target: HitTarget,
}

#[derive(Clone, Debug, Default)]
pub struct HitMap {
    targets: Vec<ClickTarget>,
    scroll_zones: Vec<(Rect, ScrollZone)>,
    scrollbars: Vec<(ScrollbarZone, ScrollbarMetrics, usize)>,
    selection_regions: Vec<Rect>,
}

impl HitMap {
    pub fn push_target(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.targets.push(ClickTarget {
                area: rect,
                drawn_rows: None,
                target,
            });
        }
    }

    pub fn push_scroll_zone(&mut self, rect: Rect, zone: ScrollZone) {
        if rect.width > 0 && rect.height > 0 {
            self.scroll_zones.push((rect, zone));
        }
    }

    pub fn push_selection_region(&mut self, rect: Rect) {
        if !rect.is_empty() {
            self.selection_regions.push(rect);
        }
    }

    pub fn selection_region_at(&self, col: u16, row: u16) -> Option<Rect> {
        self.selection_regions
            .iter()
            .rev()
            .copied()
            .find(|rect| contains(*rect, col, row))
    }

    pub fn push_scrollbar(
        &mut self,
        zone: ScrollbarZone,
        metrics: ScrollbarMetrics,
        viewport_items: usize,
    ) {
        if metrics.track_rect.width > 0 && metrics.track_rect.height > 0 {
            self.scrollbars.push((zone, metrics, viewport_items));
        }
    }

    pub fn keep_only_drawn_parts(&mut self, buffer: &Buffer) {
        for click in &mut self.targets {
            if !matches!(
                click.target,
                HitTarget::Composer | HitTarget::InlineInput(_)
            ) {
                click.drawn_rows = Some(drawn_rows(buffer, click.area));
            }
        }
    }

    fn topmost(&self, col: u16, row: u16) -> Option<&ClickTarget> {
        self.targets
            .iter()
            .rev()
            .find(|click| contains(click.area, col, row))
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.topmost(col, row)
            .filter(|click| {
                click
                    .drawn_rows
                    .as_ref()
                    .is_none_or(|rows| rows.iter().any(|drawn| contains(*drawn, col, row)))
            })
            .map(|click| &click.target)
    }

    pub fn drawn_rows_of(&self, target: &HitTarget) -> &[Rect] {
        self.targets
            .iter()
            .rev()
            .find(|click| click.target == *target)
            .and_then(|click| click.drawn_rows.as_deref())
            .unwrap_or_default()
    }

    pub fn scroll_zone_at(&self, col: u16, row: u16) -> Option<ScrollZone> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, _)| contains(*rect, col, row))
            .map(|(_, zone)| *zone)
    }

    pub fn scrollbar_at(
        &self,
        col: u16,
        row: u16,
    ) -> Option<(ScrollbarZone, ScrollbarMetrics, usize)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(_, metrics, _)| metrics.contains(col, row))
            .map(|(zone, metrics, viewport)| (*zone, *metrics, *viewport))
    }

    pub fn scrollbar_for_zone(&self, zone: ScrollbarZone) -> Option<(ScrollbarMetrics, usize)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(candidate, _, _)| *candidate == zone)
            .map(|(_, metrics, viewport)| (*metrics, *viewport))
    }
}

fn contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && col < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}
